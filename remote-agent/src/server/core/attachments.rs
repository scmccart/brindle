//! The attachment store's decisions (OpenSpec change
//! `agents-prompt-context`, design decisions 1, 2 and 4): where the cache
//! and an agent session's attachments directory are, what an upload,
//! a prompt, a discard, an adoption and a session's end write and
//! remove, and which store directories a sweep removes.
//!
//! Pure (`fcis R1`–`R3`): the core's shell (`agents.rs`) gathers the
//! environment, the clock, what a directory lists and what a session's log
//! references, calls [`plan`] or [`sweep`], and runs the [`Step`]s through
//! `server/platform/`'s store items.
//!
//! Uploads arrive in pieces (`agents-prompt-images`, decision 3):
//! [`Uploads`] holds the one each connection is sending and decides what
//! each piece and its end do ([`Uploads::piece`], [`Uploads::end`]), and a
//! connection that goes abandons it ([`Uploads::drop_client`]).
//!
//! A session's store is `<attachments directory>/<store name>`, its texts
//! and images the files `1`, `2`, … in it and its keep time the [`MARKER`] file written
//! when the session ends. What a session holds of it (the directory, the
//! name, the next id) is its [`Store`], checkpointed with it.

use std::collections::{BTreeMap, BTreeSet};

use brindle_remote_protocol::build_id;
use brindle_remote_protocol::client::UploadKind;
use brindle_transcript::{
    Attachment, AttachmentId, IMAGE_HEAD, IMAGE_LIMIT, ImageType, StoreName, UPLOAD_LIMIT, image_type,
};

use crate::acp::reduce::Store;
use crate::acp::reduce::attach::{absolute, join};
pub use crate::server::platform::Listed;

/// The most one session's store keeps, texts and images together, uploads
/// being sent counted at their declared length (`agents-prompt-images`,
/// decision 4).
pub const STORE_LIMIT: u64 = 64 * 1024 * 1024;

/// `bytes` with its size in MiB when it is a whole number of them, for a
/// refusal's limit.
fn limit_text(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    if bytes.is_multiple_of(MIB) {
        format!("{bytes} ({} MiB)", bytes / MIB)
    } else {
        bytes.to_string()
    }
}
/// How many days a store stays after its session ends, by default.
pub const DEFAULT_KEEP_DAYS: u32 = 14;
/// The longest keep time a spawn may ask for.
pub const MAX_KEEP_DAYS: u32 = 3650;
/// The file in a store directory that holds when it may be removed.
pub const MARKER: &str = "expires";
/// The attachments directory's name in the cache directory.
pub const ATTACHMENTS: &str = "attachments";
const DAY: u64 = 24 * 60 * 60;

/// The cache directory (decision 1): `BRINDLE_CACHE_DIR`, then on Windows
/// `%LOCALAPPDATA%\brindle\cache`, elsewhere `$XDG_CACHE_HOME/brindle` (an
/// absolute one) and then `~/.cache/brindle`. `var` reads the core's
/// environment (empty counts as unset); `home` is its home.
pub fn cache_dir(var: impl Fn(&str) -> Option<String>, home: Option<&str>, windows: bool) -> Option<String> {
    let set = |name: &str| var(name).filter(|value| !value.is_empty());
    if let Some(dir) = set("BRINDLE_CACHE_DIR") {
        return Some(dir);
    }
    if windows {
        return set("LOCALAPPDATA").map(|base| join(&join(&base, "brindle", true), "cache", true));
    }
    if let Some(xdg) = set("XDG_CACHE_HOME").filter(|xdg| absolute(xdg, false)) {
        return Some(join(&xdg, "brindle", false));
    }
    home.filter(|home| !home.is_empty())
        .map(|home| join(&join(home, ".cache", false), "brindle", false))
}

/// The attachments directory a session keeps its store in: the spawn's
/// (`~` and `~/…` with the agent's home), else the cache directory's
/// [`ATTACHMENTS`]. `Err` says why it has none; a relative one is kept as
/// given and refuses attaches ([`plan`]).
pub fn attachments_root(
    configured: Option<&str>,
    cache: Option<&str>,
    home: Option<&str>,
    windows: bool,
) -> Result<String, String> {
    match configured.filter(|dir| !dir.is_empty()) {
        Some(dir) => {
            let tilde = dir == "~" || dir.starts_with("~/") || (windows && dir.starts_with("~\\"));
            match (tilde, home) {
                (true, Some(home)) if dir.len() > 2 => Ok(join(home, &dir[2..], windows)),
                (true, Some(home)) => Ok(home.to_owned()),
                (true, None) => Err(format!("the attachments directory {dir:?} names a home this host doesn't have")),
                (false, _) => Ok(dir.to_owned()),
            }
        }
        None => cache
            .map(|cache| join(cache, ATTACHMENTS, windows))
            .ok_or_else(|| "this host has no cache directory (no HOME)".to_owned()),
    }
}

/// A spawn's keep time, bounded: none asked is [`DEFAULT_KEEP_DAYS`].
pub fn keep_days(asked: Option<u32>) -> u32 {
    asked.map_or(DEFAULT_KEEP_DAYS, |days| days.min(MAX_KEEP_DAYS))
}

/// A store's name: the day it was made (UTC, from `now`, seconds since
/// the epoch) and 64 random bits, `YYYYMMDD-` and 16 hex digits.
pub fn store_name(now: u64, random: u64) -> String {
    let (year, month, day) = civil(now / DAY);
    format!("{year:04}{month:02}{day:02}-{random:016x}")
}

/// Whether `name` is a store's ([`store_name`]): the only directories a
/// sweep looks at, so it never removes anything else in a directory a
/// config names.
pub fn is_store_name(name: &str) -> bool {
    StoreName::new(name).is_some()
}

/// The day `days` after 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// A marker's text: the time, in seconds since the epoch, after which the
/// store may be removed.
pub fn marker_text(until: u64) -> String {
    format!("{until}\n")
}

/// The marker of a store of sent files (`agents-sent-files`, decision 2):
/// past from the start, since the store goes with its session, and with the
/// [`owner`] that wrote it, since only that core knows its sessions. An
/// older core can't read it, and takes the store for one with no marker.
pub fn owned_marker(owner: &str) -> String {
    format!("0 {owner}\n")
}

/// The core that serves `server_dir` on `host`, as a marker names it. Other
/// cores may sweep the same directory: one of another server directory, or
/// one on a machine that has the same home.
pub fn owner(host: &str, server_dir: &str) -> String {
    format!("{:016x}", build_id::fnv1a(format!("{host}\0{server_dir}").as_bytes()))
}

/// What a store's marker says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    /// When the store may go, in seconds since the epoch.
    pub until: u64,
    /// Whose word it is, when it is for that core alone.
    pub owner: Option<String>,
}

/// A marker read back; `None` when it isn't one.
pub fn parse_marker(text: &str) -> Option<Marker> {
    let mut words = text.split_whitespace();
    let until = words.next()?.parse().ok()?;
    let owner = words.next().map(str::to_owned);
    words.next().is_none().then_some(Marker { until, owner })
}

/// What an upload is (`agents-prompt-images`, decision 1): a text, or an
/// image of one of the types that can be attached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Image(ImageType),
}

impl Kind {
    /// The kind `AGENT_UPLOAD_BEGIN` declared.
    pub fn of(kind: UploadKind) -> Self {
        match kind {
            UploadKind::Text => Self::Text,
            UploadKind::Png => Self::Image(ImageType::Png),
            UploadKind::Jpeg => Self::Image(ImageType::Jpeg),
            UploadKind::Gif => Self::Image(ImageType::Gif),
            UploadKind::Webp => Self::Image(ImageType::Webp),
        }
    }

    /// The most an upload of this kind may be (decision 4).
    pub fn limit(self) -> u64 {
        match self {
            Self::Text => UPLOAD_LIMIT as u64,
            Self::Image(_) => IMAGE_LIMIT as u64,
        }
    }

    /// The kept attachment a prompt names it as.
    pub fn attachment(self, id: AttachmentId, name: String, bytes: u64) -> Attachment {
        match self {
            Self::Text => Attachment::Text { id, name, bytes, at: None },
            Self::Image(kind) => Attachment::Image { id, name, kind, bytes, at: None },
        }
    }
}

/// An upload a connection holds until a prompt takes it (decision 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upload {
    pub session: u32,
    pub id: AttachmentId,
    pub name: String,
    pub kind: Kind,
    pub bytes: u64,
}

/// The upload a connection is sending (`agents-prompt-images`, decision
/// 3): what has arrived of it and what is known of its bytes so far.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Sending {
    number: u64,
    upload: Upload,
    got: u64,
    /// Its first bytes, up to [`IMAGE_HEAD`], for the type check.
    head: Vec<u8>,
    /// A text's last bytes that may begin a character the next piece ends.
    carry: Vec<u8>,
    /// Why it failed, once it has: its file is removed and later pieces
    /// are dropped, and its end is answered with this.
    failed: Option<UploadRefusal>,
}

/// The upload whose pieces a connection asked to have acknowledged
/// (OpenSpec change `remotes-pace-transfers`, decision 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Asked {
    number: u64,
    /// The bytes of its pieces that came, whatever became of them.
    arrived: u64,
}

/// Every connection's untaken uploads, by connection `C` and the number the
/// client gave each, and the one upload each connection is sending.
#[derive(Debug)]
pub struct Uploads<C> {
    held: BTreeMap<(C, u64), Upload>,
    sending: BTreeMap<C, Sending>,
    /// Apart from `sending`, since the pieces on their way when an upload
    /// is abandoned (its session detached or over) are acknowledged too:
    /// the client counts each of them until then. At most one a
    /// connection, until its end, the next begin, or the connection's.
    asked: BTreeMap<C, Asked>,
}

impl<C> Default for Uploads<C> {
    fn default() -> Self {
        Self {
            held: BTreeMap::new(),
            sending: BTreeMap::new(),
            asked: BTreeMap::new(),
        }
    }
}

/// Why an upload or a prompt's uploads are refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadRefusal {
    /// The number is already one of the connection's uploads.
    Taken { upload: u64 },
    /// The connection holds no such upload (for this session).
    Missing { upload: u64 },
    /// The connection is sending another upload: one goes at a time.
    InProgress { upload: u64 },
    /// It ended with fewer bytes than it declared.
    Incomplete { upload: u64, got: u64, bytes: u64 },
    /// A piece passed the length it declared.
    PastLength { upload: u64, bytes: u64 },
    /// Its bytes aren't the image type it declared (`found` what they
    /// are, when they are one).
    WrongType {
        upload: u64,
        declared: ImageType,
        found: Option<ImageType>,
    },
    /// A text whose bytes aren't UTF-8.
    NotText { upload: u64 },
    /// An end for an upload that already ended: it is dropped.
    Ended { upload: u64 },
    /// Its file couldn't be written.
    Unwritable { upload: u64, why: String },
}

impl std::fmt::Display for UploadRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Taken { upload } => write!(f, "upload {upload} is already on this connection"),
            Self::Missing { upload } => write!(f, "this connection holds no upload {upload}"),
            Self::InProgress { upload } => write!(
                f,
                "upload {upload} is still being sent on this connection; one upload goes at a time"
            ),
            Self::Incomplete { upload, got, bytes } => {
                write!(f, "upload {upload} is incomplete: {got} of its {bytes} bytes arrived")
            }
            Self::PastLength { upload, bytes } => write!(f, "upload {upload} got more than its {bytes} bytes"),
            Self::WrongType {
                upload,
                declared,
                found: Some(found),
            } => write!(f, "upload {upload}'s bytes are a {found} image, not a {declared}"),
            Self::WrongType {
                upload,
                declared,
                found: None,
            } => write!(f, "upload {upload}'s bytes aren't a {declared} image"),
            Self::NotText { upload } => write!(f, "upload {upload} isn't text: its bytes aren't UTF-8"),
            Self::Ended { upload } => write!(f, "upload {upload} has already ended, so it is dropped"),
            Self::Unwritable { upload, why } => write!(f, "upload {upload} can't be kept: {why}"),
        }
    }
}

/// What a piece does ([`Uploads::piece`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    /// Append it to upload `id`'s file.
    Append { id: AttachmentId },
    /// The upload failed with this piece: remove its file.
    Failed { id: AttachmentId },
    /// It belongs to no upload being sent, or to one that already failed:
    /// dropped (and logged, when no upload).
    Dropped { known: bool },
}

/// The bytes left over after `carry` then `data` are checked as UTF-8: the
/// start of a character the next piece ends, or `Err` for bytes that
/// can't be UTF-8 whatever follows.
fn utf8_carry(carry: &[u8], data: &[u8]) -> Result<Vec<u8>, ()> {
    let joined;
    let bytes = if carry.is_empty() {
        data
    } else {
        joined = [carry, data].concat();
        &joined
    };
    match std::str::from_utf8(bytes) {
        Ok(_) => Ok(Vec::new()),
        Err(error) if error.error_len().is_some() => Err(()),
        Err(error) => Ok(bytes[error.valid_up_to()..].to_vec()),
    }
}

impl<C: Ord + Copy> Uploads<C> {
    /// Why `client` can't begin upload number `upload`: it is already one
    /// of its uploads, or another is being sent.
    pub fn refusal(&self, client: C, upload: u64) -> Option<UploadRefusal> {
        if let Some(sending) = self.sending.get(&client) {
            return Some(if sending.number == upload {
                UploadRefusal::Taken { upload }
            } else {
                UploadRefusal::InProgress { upload: sending.number }
            });
        }
        self.held
            .contains_key(&(client, upload))
            .then_some(UploadRefusal::Taken { upload })
    }

    /// `client` begins upload number `number`, its file made
    /// ([`StoreEvent::Begin`]'s steps run).
    pub fn begin(&mut self, client: C, number: u64, upload: Upload) {
        self.sending.insert(
            client,
            Sending {
                number,
                upload,
                got: 0,
                head: Vec::new(),
                carry: Vec::new(),
                failed: None,
            },
        );
    }

    /// `client` asked, with upload `number`'s begin, that each of its pieces
    /// is acknowledged.
    pub fn acknowledge(&mut self, client: C, number: u64) {
        self.asked.insert(client, Asked { number, arrived: 0 });
    }

    /// A piece of `len` bytes of `client`'s upload `number` came: how much
    /// of the upload has, when that is to be acknowledged. It is so for a
    /// failed or abandoned upload too.
    pub fn arrived(&mut self, client: C, number: u64, len: usize) -> Option<u64> {
        let asked = self.asked.get_mut(&client).filter(|asked| asked.number == number)?;
        asked.arrived = asked.arrived.saturating_add(len as u64);
        Some(asked.arrived)
    }

    /// A piece of `client`'s upload `number` (of `session`): appended,
    /// failing the upload (past its length, not its type, not text), or
    /// dropped.
    pub fn piece(&mut self, client: C, session: u32, number: u64, data: &[u8]) -> Piece {
        let Some(sending) = self
            .sending
            .get_mut(&client)
            .filter(|sending| sending.number == number && sending.upload.session == session)
        else {
            return Piece::Dropped { known: false };
        };
        if sending.failed.is_some() {
            return Piece::Dropped { known: true };
        }
        let id = sending.upload.id;
        let bytes = sending.upload.bytes;
        if sending.got + data.len() as u64 > bytes {
            sending.failed = Some(UploadRefusal::PastLength { upload: number, bytes });
            return Piece::Failed { id };
        }
        sending.got += data.len() as u64;
        let room = IMAGE_HEAD.saturating_sub(sending.head.len()).min(data.len());
        sending.head.extend_from_slice(&data[..room]);
        let failed = match sending.upload.kind {
            Kind::Image(declared) => {
                let enough = sending.head.len() as u64 >= (IMAGE_HEAD as u64).min(bytes);
                let found = image_type(&sending.head);
                (enough && found != Some(declared)).then_some(UploadRefusal::WrongType {
                    upload: number,
                    declared,
                    found,
                })
            }
            Kind::Text => match utf8_carry(&sending.carry, data) {
                Ok(carry) => {
                    sending.carry = carry;
                    None
                }
                Err(()) => Some(UploadRefusal::NotText { upload: number }),
            },
        };
        match failed {
            Some(refusal) => {
                sending.failed = Some(refusal);
                Piece::Failed { id }
            }
            None => Piece::Append { id },
        }
    }

    /// `client`'s upload couldn't be written: it fails, and its file goes.
    pub fn fail(&mut self, client: C, why: String) -> Option<AttachmentId> {
        let sending = self.sending.get_mut(&client)?;
        sending.failed.get_or_insert(UploadRefusal::Unwritable {
            upload: sending.number,
            why,
        });
        Some(sending.upload.id)
    }

    /// `AGENT_UPLOAD_END` of `client`'s upload `number` (of `session`): the
    /// complete upload is held until a prompt takes it (its file then
    /// sealed), with its id; or the refusal, with the id of the file to
    /// remove when there is one.
    pub fn end(
        &mut self,
        client: C,
        session: u32,
        number: u64,
    ) -> Result<AttachmentId, (Option<AttachmentId>, UploadRefusal)> {
        if self.asked.get(&client).is_some_and(|asked| asked.number == number) {
            self.asked.remove(&client);
        }
        let current = self
            .sending
            .get(&client)
            .is_some_and(|sending| sending.number == number && sending.upload.session == session);
        if !current {
            let ended = self
                .held
                .get(&(client, number))
                .filter(|held| held.session == session)
                .map(|held| held.id);
            return match ended {
                Some(id) => {
                    self.held.remove(&(client, number));
                    Err((Some(id), UploadRefusal::Ended { upload: number }))
                }
                None => Err((None, UploadRefusal::Missing { upload: number })),
            };
        }
        let Some(sending) = self.sending.remove(&client) else {
            return Err((None, UploadRefusal::Missing { upload: number }));
        };
        let id = sending.upload.id;
        let refusal = match (sending.failed, sending.upload.kind) {
            (Some(refusal), _) => Some(refusal),
            _ if sending.got < sending.upload.bytes => Some(UploadRefusal::Incomplete {
                upload: number,
                got: sending.got,
                bytes: sending.upload.bytes,
            }),
            (None, Kind::Image(declared)) => {
                let found = image_type(&sending.head);
                (found != Some(declared)).then_some(UploadRefusal::WrongType {
                    upload: number,
                    declared,
                    found,
                })
            }
            (None, Kind::Text) => (!sending.carry.is_empty()).then_some(UploadRefusal::NotText { upload: number }),
        };
        match refusal {
            Some(refusal) => Err((Some(id), refusal)),
            None => {
                self.held.insert((client, number), sending.upload);
                Ok(id)
            }
        }
    }

    /// The uploads a prompt of `session` names, in its order, taken from
    /// `client`: all of them; or, when one is missing (or another
    /// session's), the refusal, with the session's others it names gone,
    /// as any refused prompt's are (decision 3). A number named twice is
    /// missing the second time.
    pub fn take(&mut self, client: C, session: u32, uploads: &[u64]) -> Result<Vec<Upload>, UploadRefusal> {
        let mut seen = BTreeSet::new();
        for upload in uploads {
            let held = self.held.get(&(client, *upload)).filter(|held| held.session == session);
            if held.is_none() || !seen.insert(*upload) {
                self.held
                    .retain(|(holder, number), held| !(*holder == client && held.session == session && uploads.contains(number)));
                return Err(UploadRefusal::Missing { upload: *upload });
            }
        }
        Ok(uploads
            .iter()
            .filter_map(|upload| self.held.remove(&(client, *upload)))
            .collect())
    }

    /// What `client` held and was sending (of `session` alone, when
    /// given), now that it closed or detached: abandoned, complete or not.
    pub fn drop_client(&mut self, client: C, session: Option<u32>) -> Vec<Upload> {
        let of = |held: &Upload| session.is_none_or(|session| held.session == session);
        let (gone, kept): (BTreeMap<_, _>, _) = std::mem::take(&mut self.held)
            .into_iter()
            .partition(|((holder, _), held)| *holder == client && of(held));
        self.held = kept;
        let mut gone: Vec<Upload> = gone.into_values().collect();
        if self.sending.get(&client).is_some_and(|sending| of(&sending.upload)) {
            gone.extend(self.sending.remove(&client).map(|sending| sending.upload));
        }
        if session.is_none() {
            self.asked.remove(&client);
        }
        gone
    }

    /// What was uploaded and was being sent for `session`, now that it
    /// ended.
    pub fn drop_session(&mut self, session: u32) -> Vec<Upload> {
        let (gone, kept): (BTreeMap<_, _>, _) = std::mem::take(&mut self.held)
            .into_iter()
            .partition(|(_, held)| held.session == session);
        self.held = kept;
        let (sent, sending): (BTreeMap<_, _>, _) = std::mem::take(&mut self.sending)
            .into_iter()
            .partition(|(_, sending)| sending.upload.session == session);
        self.sending = sending;
        gone.into_values()
            .chain(sent.into_values().map(|sending| sending.upload))
            .collect()
    }

    /// The ids of `session`'s untaken uploads and of the ones being sent:
    /// still referenced.
    pub fn of_session(&self, session: u32) -> impl Iterator<Item = AttachmentId> + '_ {
        self.held
            .values()
            .chain(self.sending.values().map(|sending| &sending.upload))
            .filter(move |held| held.session == session)
            .map(|held| held.id)
    }
}

/// What [`plan`] is given of one session's store.
#[derive(Debug, Clone, Copy)]
pub struct StoreState<'a> {
    pub store: &'a Store,
    /// Whether the shell found the store's directory, and the attachments
    /// directory it is in, private to the user (`Err` the reason); checked
    /// at an attach only.
    pub private: Result<(), &'a str>,
    /// The texts the store holds, with their sizes.
    pub kept: &'a BTreeMap<AttachmentId, u64>,
    /// The texts the session's log, its queue slot and its untaken uploads
    /// name.
    pub referenced: &'a BTreeSet<AttachmentId>,
}

/// What happened to a session's store.
#[derive(Debug, Clone, Copy)]
pub enum StoreEvent<'a> {
    /// `AGENT_UPLOAD_BEGIN` (`agents-prompt-images`, decision 3), given
    /// the id the store's [`Store::take_id`] gave, checked before any byte
    /// arrives.
    Begin { id: AttachmentId, kind: Kind, bytes: u64 },
    /// What the session references changed: a prompt took uploads or was
    /// refused, a queued or held prompt was discarded or sent, log entries
    /// were trimmed, a connection closed. Unreferenced texts go.
    Changed,
    /// An adopting core listed the store's directory: its texts are known
    /// again, and those nothing references (uploads no prompt took before
    /// the restart) go.
    Adopted { listing: &'a [Listed] },
    /// The session's record is dropped (never an agent's exit, decision 4):
    /// the marker says when the store may go, or it goes at once with 0
    /// days.
    Ended,
}

/// What the shell does to the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Make the attachments directory and the store's, private.
    MakeDirs { root: String, dir: String },
    /// Make the upload's file, empty, for its pieces to be appended to and
    /// then sealed read-only.
    Create { id: AttachmentId, file: String },
    /// A kept text, with its size, known again after an adoption.
    Know { id: AttachmentId, bytes: u64 },
    Remove { id: AttachmentId, file: String },
    /// Write the marker with this text.
    Mark { file: String, text: String },
    RemoveDir { dir: String },
}

/// Why an attach is refused (decision 11), as the client is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    TooLong { kind: Kind, bytes: u64 },
    StoreFull { held: u64 },
    /// The session has no store directory, or it isn't absolute.
    NoStore { why: String },
    DirectoryNotPrivate { path: String, why: String },
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLong { kind, bytes } => write!(
                f,
                "the attached {} is {bytes} bytes, over the limit of {}",
                match kind {
                    Kind::Text => "text",
                    Kind::Image(_) => "image",
                },
                limit_text(kind.limit())
            ),
            Self::StoreFull { held } => write!(
                f,
                "the conversation's attachments hold {held} bytes, and the limit is {}",
                limit_text(STORE_LIMIT)
            ),
            Self::NoStore { why } => write!(f, "attachments can't be kept: {why}"),
            Self::DirectoryNotPrivate { path, why } => {
                write!(f, "the attachments directory {path} isn't private: {why}")
            }
        }
    }
}

/// What `event` does to the store `state` describes, at `now` (seconds
/// since the epoch); an attach may be refused.
pub fn plan(state: StoreState<'_>, event: StoreEvent<'_>, now: u64) -> Result<Vec<Step>, Refusal> {
    let store = state.store;
    match event {
        StoreEvent::Begin { id, kind, bytes } => {
            if bytes > kind.limit() {
                return Err(Refusal::TooLong { kind, bytes });
            }
            let held: u64 = state.kept.values().sum();
            if held + bytes > STORE_LIMIT {
                return Err(Refusal::StoreFull { held });
            }
            if store.root.is_empty() {
                return Err(Refusal::NoStore {
                    why: "the session has no attachments directory".to_owned(),
                });
            }
            if !absolute(&store.root, store.windows) {
                return Err(Refusal::NoStore {
                    why: format!("the attachments directory {} isn't absolute", store.root),
                });
            }
            let (Some(dir), Some(file)) = (store.dir(), store.file(id)) else {
                return Err(Refusal::NoStore {
                    why: "the session's store has no name".to_owned(),
                });
            };
            if let Err(why) = state.private {
                return Err(Refusal::DirectoryNotPrivate {
                    path: store.root.clone(),
                    why: why.to_owned(),
                });
            }
            Ok(vec![
                Step::MakeDirs {
                    root: store.root.clone(),
                    dir,
                },
                Step::Create { id, file },
            ])
        }
        StoreEvent::Changed => Ok(unreferenced(store, state.kept.keys().copied(), state.referenced)),
        StoreEvent::Adopted { listing } => {
            let ids: Vec<(AttachmentId, u64)> = listing
                .iter()
                .filter(|listed| !listed.dir)
                .filter_map(|listed| file_id(&listed.name).map(|id| (id, listed.bytes)))
                .collect();
            let mut steps: Vec<Step> = ids
                .iter()
                .filter(|(id, _)| state.referenced.contains(id))
                .map(|(id, bytes)| Step::Know { id: *id, bytes: *bytes })
                .collect();
            steps.extend(unreferenced(store, ids.iter().map(|(id, _)| *id), state.referenced));
            Ok(steps)
        }
        StoreEvent::Ended => Ok(match store.dir() {
            None => Vec::new(),
            Some(dir) if store.keep_days == 0 => vec![Step::RemoveDir { dir }],
            Some(dir) => vec![Step::Mark {
                file: join(&dir, MARKER, store.windows),
                text: marker_text(now + u64::from(store.keep_days) * DAY),
            }],
        }),
    }
}

/// The removals of `kept` texts nothing references.
fn unreferenced(
    store: &Store,
    kept: impl Iterator<Item = AttachmentId>,
    referenced: &BTreeSet<AttachmentId>,
) -> Vec<Step> {
    kept.filter(|id| !referenced.contains(id))
        .filter_map(|id| store.file(id).map(|file| Step::Remove { id, file }))
        .collect()
}

/// The id a store's file is named by: a decimal number from 1, written
/// as [`Store::file`] names it.
pub fn file_id(name: &str) -> Option<AttachmentId> {
    let id: u64 = name.parse().ok()?;
    (id > 0 && id.to_string() == name).then_some(AttachmentId(id))
}

/// A store directory a sweep found in an attachments directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Its path.
    pub dir: String,
    /// Its marker, when it has a readable one.
    pub marker: Option<Marker>,
    /// When it, or the newest file in it, was last written.
    pub newest: Option<u64>,
}

impl Found {
    /// Whether it holds the files an agent sent, and not attachments: only
    /// such a store's marker names its owner.
    pub fn is_sent(&self) -> bool {
        self.marker.as_ref().is_some_and(|marker| marker.owner.is_some())
    }
}

/// The store directories of `found` a sweep at `now` removes (decision 4):
/// each whose marker's time has passed, and each with no marker (its core
/// died before its session ended) whose newest file is older than
/// [`DEFAULT_KEEP_DAYS`]; never a live session's. A marker with an owner
/// counts only when that is `own`, this core, which must know all of its
/// sessions; to any other it is no marker.
pub fn sweep(found: &[Found], live: &BTreeSet<String>, own: Option<&str>, now: u64) -> Vec<Step> {
    found
        .iter()
        .filter(|found| !live.contains(&found.dir))
        .filter(|found| {
            let due = found
                .marker
                .as_ref()
                .filter(|marker| marker.owner.is_none() || marker.owner.as_deref() == own)
                .map(|marker| marker.until)
                .or_else(|| found.newest.map(|newest| newest + u64::from(DEFAULT_KEEP_DAYS) * DAY));
            due.is_some_and(|due| due <= now)
        })
        .map(|found| Step::RemoveDir { dir: found.dir.clone() })
        .collect()
}

/// When to sweep which attachments directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SweepAt<'a> {
    /// A core's start: the default attachments directory.
    CoreStart { default: Option<&'a str> },
    /// A session starting or ending: its attachments directory, which a
    /// config may have named.
    Session { root: &'a str },
}

/// The attachments directory a sweep at `at` lists, if any.
pub fn sweep_root(at: SweepAt<'_>) -> Option<&str> {
    match at {
        SweepAt::CoreStart { default } => default,
        SweepAt::Session { root } => (!root.is_empty()).then_some(root),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: BTreeMap<String, String> = pairs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        move |name| pairs.get(name).cloned()
    }

    fn store() -> Store {
        Store {
            root: "/c/attachments".into(),
            name: "20261128-00000000000000ab".into(),
            next: 1,
            keep_days: 14,
            home: Some("/home/u".into()),
            windows: false,
        }
    }

    const DIR: &str = "/c/attachments/20261128-00000000000000ab";

    fn file(id: u64) -> String {
        format!("{DIR}/{id}")
    }

    fn state<'a>(
        store: &'a Store,
        kept: &'a BTreeMap<AttachmentId, u64>,
        referenced: &'a BTreeSet<AttachmentId>,
    ) -> StoreState<'a> {
        StoreState {
            store,
            private: Ok(()),
            kept,
            referenced,
        }
    }

    fn ids(ids: &[u64]) -> BTreeSet<AttachmentId> {
        ids.iter().map(|id| AttachmentId(*id)).collect()
    }

    fn kept(pairs: &[(u64, u64)]) -> BTreeMap<AttachmentId, u64> {
        pairs.iter().map(|(id, bytes)| (AttachmentId(*id), *bytes)).collect()
    }

    // --- where -----------------------------------------------------------

    #[test]
    fn the_cache_directory_follows_each_rule_on_each_platform() {
        let home = Some("/home/u");
        assert_eq!(cache_dir(env(&[("BRINDLE_CACHE_DIR", "/t/c")]), home, false).as_deref(), Some("/t/c"));
        assert_eq!(
            cache_dir(env(&[("BRINDLE_CACHE_DIR", "C:\\t"), ("LOCALAPPDATA", "C:\\L")]), None, true).as_deref(),
            Some("C:\\t")
        );
        assert_eq!(cache_dir(env(&[("XDG_CACHE_HOME", "/x")]), home, false).as_deref(), Some("/x/brindle"));
        // A relative XDG_CACHE_HOME is ignored, as the spec says.
        assert_eq!(cache_dir(env(&[("XDG_CACHE_HOME", "x")]), home, false).as_deref(), Some("/home/u/.cache/brindle"));
        assert_eq!(cache_dir(env(&[("BRINDLE_CACHE_DIR", "")]), home, false).as_deref(), Some("/home/u/.cache/brindle"));
        assert_eq!(cache_dir(env(&[]), None, false), None);
        assert_eq!(
            cache_dir(env(&[("LOCALAPPDATA", "C:\\Users\\u\\AppData\\Local"), ("XDG_CACHE_HOME", "/x")]), home, true).as_deref(),
            Some("C:\\Users\\u\\AppData\\Local\\brindle\\cache")
        );
        assert_eq!(cache_dir(env(&[]), Some("C:\\Users\\u"), true), None);
    }

    #[test]
    fn a_sessions_attachments_directory_is_its_spawns_else_the_caches() {
        let cache = Some("/home/u/.cache/brindle");
        let home = Some("/home/u");
        assert_eq!(attachments_root(None, cache, home, false), Ok("/home/u/.cache/brindle/attachments".into()));
        assert_eq!(attachments_root(Some(""), cache, home, false), Ok("/home/u/.cache/brindle/attachments".into()));
        assert_eq!(attachments_root(Some("~/att"), cache, home, false), Ok("/home/u/att".into()));
        assert_eq!(attachments_root(Some("/srv/att"), cache, home, false), Ok("/srv/att".into()));
        // A relative one is kept, and refuses attaches.
        assert_eq!(attachments_root(Some("att"), cache, home, false), Ok("att".into()));
        assert!(attachments_root(Some("~/att"), cache, None, false).is_err());
        assert!(attachments_root(None, None, home, false).is_err());
        assert_eq!(
            attachments_root(Some("~\\att"), None, Some("C:\\Users\\u"), true),
            Ok("C:\\Users\\u\\att".into())
        );
        assert_eq!(
            attachments_root(None, Some("C:\\L\\brindle\\cache"), None, true),
            Ok("C:\\L\\brindle\\cache\\attachments".into())
        );
    }

    #[test]
    fn keep_days_default_to_14_and_are_bounded() {
        assert_eq!(keep_days(None), 14);
        assert_eq!(keep_days(Some(0)), 0);
        assert_eq!(keep_days(Some(3650)), 3650);
        assert_eq!(keep_days(Some(9999)), 3650);
    }

    #[test]
    fn a_store_is_named_by_its_day_and_random_bits() {
        // 2026-11-28T12:00:00Z.
        let name = store_name(1_795_867_200, 0xab);
        assert_eq!(name, "20261128-00000000000000ab");
        assert!(is_store_name(&name));
        assert_eq!(store_name(0, u64::MAX), "19700101-ffffffffffffffff");
        // 2000-02-29 (a leap day) and 2100-03-01.
        assert_eq!(&store_name(951_782_400, 0)[..8], "20000229");
        assert_eq!(&store_name(4_107_542_400, 0)[..8], "21000301");
        for other in ["20261128-00000000000000AB", "2026112800000000000000ab0", "x", "20261128-0000000000000ab", "expires", "1"] {
            assert!(!is_store_name(other), "{other}");
        }
    }

    #[test]
    fn a_marker_round_trips() {
        assert_eq!(parse_marker(&marker_text(42)), Some(Marker { until: 42, owner: None }));
        for none in ["soon", "", "-1", "1 a b", "a 1"] {
            assert_eq!(parse_marker(none), None, "{none:?}");
        }
        let own = owner("a8", "/run/user/1000/brindle");
        assert_eq!(parse_marker(&owned_marker(&own)), Some(Marker { until: 0, owner: Some(own.clone()) }));
        // Read whole by a sweep, and no time to a core that knows no owner.
        assert!(owned_marker(&own).len() <= 64 && owned_marker(&own).trim().parse::<u64>().is_err());
        for other in [owner("a9", "/run/user/1000/brindle"), owner("a8", "/tmp/brindle"), owner("a8/run/user", "/1000/brindle")] {
            assert_ne!(other, own);
        }
    }

    // --- uploads ---------------------------------------------------------

    fn upload(session: u32, id: u64) -> Upload {
        Upload {
            session,
            id: AttachmentId(id),
            name: format!("u{id}"),
            kind: Kind::Text,
            bytes: 3,
        }
    }

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    fn image(session: u32, id: u64, bytes: u64) -> Upload {
        Upload {
            kind: Kind::Image(ImageType::Png),
            bytes,
            ..upload(session, id)
        }
    }

    /// Adds a complete upload of `ok\n`, as a begin, one piece and an end.
    trait Add {
        fn add(&mut self, client: u32, number: u64, upload: Upload);
    }

    impl Add for Uploads<u32> {
        fn add(&mut self, client: u32, number: u64, upload: Upload) {
            let (session, id) = (upload.session, upload.id);
            self.begin(client, number, upload);
            assert_eq!(self.piece(client, session, number, b"ok\n"), Piece::Append { id });
            assert_eq!(self.end(client, session, number), Ok(id));
        }
    }

    /// Task 2.1: an image in pieces, its type checked once its head has
    /// arrived, held once it ends, then taken by a prompt.
    #[test]
    fn an_upload_in_pieces_is_held_once_it_ends_whole() {
        let mut uploads = Uploads::default();
        let id = AttachmentId(1);
        uploads.begin(1, 7, image(5, 1, 20));
        assert_eq!(uploads.of_session(5).collect::<Vec<_>>(), [id], "an upload being sent is referenced");
        assert_eq!(uploads.piece(1, 5, 7, &PNG[..5]), Piece::Append { id });
        assert_eq!(uploads.piece(1, 5, 7, &PNG[5..]), Piece::Append { id });
        assert_eq!(uploads.piece(1, 5, 7, &[0; 4]), Piece::Append { id });
        assert_eq!(uploads.end(1, 5, 7), Ok(id));
        assert_eq!(uploads.refusal(1, 8), None, "the next upload may begin");
        let taken = uploads.take(1, 5, &[7]).unwrap();
        assert_eq!(taken, [image(5, 1, 20)]);
        assert_eq!(
            taken[0].kind.attachment(taken[0].id, taken[0].name.clone(), taken[0].bytes),
            Attachment::Image {
                id,
                name: "u1".into(),
                kind: ImageType::Png,
                bytes: 20,
                at: None
            }
        );
    }

    /// Task 2.1: one upload at a time on a connection; another
    /// connection's goes beside it.
    #[test]
    fn a_second_upload_on_a_connection_waits_for_the_first() {
        let mut uploads = Uploads::default();
        uploads.begin(1, 7, image(5, 1, 20));
        assert_eq!(uploads.refusal(1, 8), Some(UploadRefusal::InProgress { upload: 7 }));
        assert_eq!(uploads.refusal(1, 7), Some(UploadRefusal::Taken { upload: 7 }));
        assert_eq!(uploads.refusal(2, 7), None);
        assert_eq!(
            UploadRefusal::InProgress { upload: 7 }.to_string(),
            "upload 7 is still being sent on this connection; one upload goes at a time"
        );
    }

    /// Task 2.1: a piece passing the declared length fails the upload at
    /// once, later pieces are dropped, and its end says why.
    #[test]
    fn a_piece_past_the_declared_length_fails_the_upload() {
        let mut uploads = Uploads::default();
        let id = AttachmentId(1);
        uploads.begin(1, 7, image(5, 1, 8));
        assert_eq!(uploads.piece(1, 5, 7, &PNG[..8]), Piece::Append { id });
        assert_eq!(uploads.piece(1, 5, 7, b"!"), Piece::Failed { id });
        assert_eq!(uploads.piece(1, 5, 7, b"!"), Piece::Dropped { known: true });
        let refusal = UploadRefusal::PastLength { upload: 7, bytes: 8 };
        assert_eq!(uploads.end(1, 5, 7), Err((Some(id), refusal.clone())));
        assert_eq!(refusal.to_string(), "upload 7 got more than its 8 bytes");
        assert_eq!(uploads.of_session(5).count(), 0, "nothing of it is referenced");
    }

    /// `remotes-pace-transfers` 3.1: each piece of an upload that asked is
    /// counted, a failed one's and an abandoned one's too, since the client
    /// waits for each; and no other upload's.
    #[test]
    fn every_piece_of_an_upload_that_asked_is_acknowledged_whatever_became_of_it() {
        let mut uploads = Uploads::default();
        uploads.begin(1, 7, image(5, 1, 8));
        assert_eq!(uploads.arrived(1, 7, 8), None, "it didn't ask");
        uploads.end(1, 5, 7).unwrap_err();

        uploads.begin(1, 8, image(5, 2, 8));
        uploads.acknowledge(1, 8);
        assert_eq!(uploads.arrived(1, 8, 8), Some(8));
        uploads.piece(1, 5, 8, &PNG[..8]);
        assert_eq!(uploads.arrived(1, 8, 3), Some(11), "past its length");
        assert_eq!(uploads.piece(1, 5, 8, b"123"), Piece::Failed { id: AttachmentId(2) });
        assert_eq!(uploads.arrived(1, 8, 1), Some(12), "after it failed");
        assert_eq!((uploads.arrived(1, 7, 1), uploads.arrived(2, 8, 1)), (None, None), "no other's");
        uploads.end(1, 5, 8).unwrap_err();
        assert_eq!(uploads.arrived(1, 8, 1), None, "after its end");

        // The session is detached, or ends, with pieces on their way.
        for detached in [true, false] {
            uploads.begin(1, 9, image(5, 3, 8));
            uploads.acknowledge(1, 9);
            let gone = if detached { uploads.drop_client(1, Some(5)) } else { uploads.drop_session(5) };
            assert_eq!(gone.len(), 1);
            assert_eq!(uploads.arrived(1, 9, 4), Some(4), "{detached}");
            assert_eq!(uploads.piece(1, 5, 9, &PNG[..4]), Piece::Dropped { known: false });
        }
        uploads.drop_client(1, None);
        assert_eq!(uploads.arrived(1, 9, 4), None, "its connection is gone");
    }

    /// Task 2.1: an end with too few bytes is incomplete, and its file goes.
    #[test]
    fn an_end_with_too_few_bytes_is_incomplete() {
        let mut uploads = Uploads::default();
        uploads.begin(1, 7, image(5, 1, 2_097_152));
        assert_eq!(uploads.piece(1, 5, 7, b"\x89PNG\r\n"), Piece::Append { id: AttachmentId(1) });
        let refusal = UploadRefusal::Incomplete {
            upload: 7,
            got: 6,
            bytes: 2_097_152,
        };
        assert_eq!(uploads.end(1, 5, 7), Err((Some(AttachmentId(1)), refusal.clone())));
        assert_eq!(refusal.to_string(), "upload 7 is incomplete: 6 of its 2097152 bytes arrived");
        assert_eq!(uploads.of_session(5).count(), 0);
    }

    /// Task 2.1: bytes that aren't the declared type fail when the head has
    /// arrived; a short image is checked at its end; a name decides nothing.
    #[test]
    fn bytes_of_another_type_or_no_type_are_the_wrong_type() {
        let mut uploads = Uploads::default();
        let id = AttachmentId(1);
        uploads.begin(1, 7, image(5, 1, 4));
        assert_eq!(uploads.piece(1, 5, 7, b"\xff\xd8\xff\xe0"), Piece::Failed { id });
        let jpeg = UploadRefusal::WrongType {
            upload: 7,
            declared: ImageType::Png,
            found: Some(ImageType::Jpeg),
        };
        assert_eq!(uploads.end(1, 5, 7), Err((Some(id), jpeg.clone())));
        assert_eq!(jpeg.to_string(), "upload 7's bytes are a JPEG image, not a PNG");

        // Twelve bytes that are no image: refused with its twelfth byte.
        let id = AttachmentId(2);
        uploads.begin(1, 8, Upload { kind: Kind::Image(ImageType::Webp), ..image(5, 2, 40) });
        assert_eq!(uploads.piece(1, 5, 8, b"RIFF\0\0\0\0WAV"), Piece::Append { id });
        assert_eq!(uploads.piece(1, 5, 8, b"E"), Piece::Failed { id });
        let none = UploadRefusal::WrongType {
            upload: 8,
            declared: ImageType::Webp,
            found: None,
        };
        assert_eq!(uploads.end(1, 5, 8), Err((Some(id), none.clone())));
        assert_eq!(none.to_string(), "upload 8's bytes aren't a WebP image");

        // An empty image ends as no image.
        uploads.begin(1, 9, image(5, 3, 0));
        assert!(matches!(uploads.end(1, 5, 9), Err((Some(_), UploadRefusal::WrongType { found: None, .. }))));
    }

    /// Task 2.1: a text's bytes are checked as UTF-8 across piece
    /// boundaries: a character split between two pieces is text, a
    /// character left open at the end, or bytes no character starts, aren't.
    #[test]
    fn utf8_is_checked_across_a_piece_boundary() {
        let mut uploads = Uploads::default();
        let text = |id, bytes| Upload {
            bytes,
            ..upload(5, id)
        };
        let euro = "€".as_bytes();
        uploads.begin(1, 1, text(1, 7));
        assert_eq!(uploads.piece(1, 5, 1, &[b'a', euro[0]]), Piece::Append { id: AttachmentId(1) });
        assert_eq!(uploads.piece(1, 5, 1, &euro[1..2]), Piece::Append { id: AttachmentId(1) });
        assert_eq!(uploads.piece(1, 5, 1, &[euro[2], b'b', b'c', b'\n']), Piece::Append { id: AttachmentId(1) });
        assert_eq!(uploads.end(1, 5, 1), Ok(AttachmentId(1)));

        uploads.begin(1, 2, text(2, 2));
        assert_eq!(uploads.piece(1, 5, 2, &[b'a', euro[0]]), Piece::Append { id: AttachmentId(2) });
        let open = UploadRefusal::NotText { upload: 2 };
        assert_eq!(uploads.end(1, 5, 2), Err((Some(AttachmentId(2)), open.clone())));
        assert_eq!(open.to_string(), "upload 2 isn't text: its bytes aren't UTF-8");

        uploads.begin(1, 3, text(3, 4));
        assert_eq!(uploads.piece(1, 5, 3, &[euro[0]]), Piece::Append { id: AttachmentId(3) });
        assert_eq!(uploads.piece(1, 5, 3, b"abc"), Piece::Failed { id: AttachmentId(3) });

        assert_eq!(utf8_carry(b"", b"\xff"), Err(()));
        assert_eq!(utf8_carry(&euro[..1], &euro[1..2]), Ok(euro[..2].to_vec()));
        assert_eq!(utf8_carry(&euro[..2], &euro[2..]), Ok(Vec::new()));
    }

    /// Task 2.1 (design decision 3): a piece for no upload, or another
    /// session's, is dropped; an end of an upload that already ended drops
    /// it, and an end of one there never was says so.
    #[test]
    fn pieces_and_ends_of_unknown_uploads_are_refused() {
        let mut uploads = Uploads::default();
        assert_eq!(uploads.piece(1, 5, 7, b"x"), Piece::Dropped { known: false });
        uploads.begin(1, 7, upload(5, 1));
        assert_eq!(uploads.piece(1, 6, 7, b"x"), Piece::Dropped { known: false });
        assert_eq!(uploads.piece(1, 5, 8, b"x"), Piece::Dropped { known: false });
        assert_eq!(uploads.piece(2, 5, 7, b"x"), Piece::Dropped { known: false });
        assert_eq!(uploads.end(1, 5, 8), Err((None, UploadRefusal::Missing { upload: 8 })));
        assert_eq!(uploads.piece(1, 5, 7, b"ok\n"), Piece::Append { id: AttachmentId(1) });
        assert_eq!(uploads.end(1, 5, 7), Ok(AttachmentId(1)));
        assert_eq!(uploads.end(1, 5, 7), Err((Some(AttachmentId(1)), UploadRefusal::Ended { upload: 7 })));
        assert_eq!(uploads.of_session(5).count(), 0, "an upload ended twice is dropped");
        assert_eq!(
            UploadRefusal::Ended { upload: 7 }.to_string(),
            "upload 7 has already ended, so it is dropped"
        );
    }

    /// Task 2.1: a write failure fails the upload, and its end says so.
    #[test]
    fn a_write_failure_fails_the_upload() {
        let mut uploads = Uploads::default();
        assert_eq!(uploads.fail(1, "disk full".into()), None);
        uploads.begin(1, 7, upload(5, 1));
        assert_eq!(uploads.fail(1, "disk full".into()), Some(AttachmentId(1)));
        assert_eq!(uploads.piece(1, 5, 7, b"ok\n"), Piece::Dropped { known: true });
        let (_, refusal) = uploads.end(1, 5, 7).unwrap_err();
        assert_eq!(refusal.to_string(), "upload 7 can't be kept: disk full");
    }

    #[test]
    fn a_prompt_takes_all_of_its_uploads_or_none() {
        let mut uploads = Uploads::default();
        uploads.add(1, 1, upload(5, 1));
        uploads.add(1, 2, upload(5, 2));
        uploads.add(2, 1, upload(5, 3));
        assert_eq!(uploads.refusal(1, 1), Some(UploadRefusal::Taken { upload: 1 }));
        assert_eq!(UploadRefusal::Taken { upload: 1 }.to_string(), "upload 1 is already on this connection");
        assert_eq!(uploads.refusal(1, 3), None);
        // Another session's is missing, and that one is left alone.
        assert_eq!(uploads.take(1, 6, &[1]), Err(UploadRefusal::Missing { upload: 1 }));
        assert_eq!(uploads.of_session(5).count(), 3);
        // In the prompt's order.
        assert_eq!(uploads.take(1, 5, &[2, 1]), Ok(vec![upload(5, 2), upload(5, 1)]));
        assert_eq!(uploads.take(1, 5, &[1]), Err(UploadRefusal::Missing { upload: 1 }));
        assert_eq!(uploads.of_session(5).collect::<Vec<_>>(), [AttachmentId(3)]);

        // One missing: the prompt is refused, and its others go with it.
        uploads.add(1, 4, upload(5, 4));
        uploads.add(1, 5, upload(5, 5));
        assert_eq!(uploads.take(1, 5, &[4, 7]), Err(UploadRefusal::Missing { upload: 7 }));
        assert_eq!(UploadRefusal::Missing { upload: 7 }.to_string(), "this connection holds no upload 7");
        assert_eq!(uploads.of_session(5).collect::<BTreeSet<_>>(), BTreeSet::from([AttachmentId(3), AttachmentId(5)]));
        // So does one named twice.
        assert_eq!(uploads.take(1, 5, &[5, 5]), Err(UploadRefusal::Missing { upload: 5 }));
        assert_eq!(uploads.of_session(5).collect::<Vec<_>>(), [AttachmentId(3)]);
    }

    #[test]
    fn a_closing_connection_or_ending_session_gives_up_its_uploads() {
        let mut uploads = Uploads::default();
        uploads.add(1, 1, upload(5, 1));
        uploads.add(2, 1, upload(5, 2));
        uploads.add(2, 2, upload(6, 3));
        uploads.add(2, 3, upload(7, 4));
        assert_eq!(uploads.drop_client(2, Some(7)), [upload(7, 4)]);
        assert_eq!(uploads.drop_client(2, None), [upload(5, 2), upload(6, 3)]);
        assert_eq!(uploads.drop_client(2, None), []);
        assert_eq!(uploads.drop_session(5), [upload(5, 1)]);
        assert_eq!(uploads.of_session(5).count(), 0);

        // Task 2.1: a connection closing mid-upload abandons it, as does
        // its session ending; another session's detach leaves it.
        uploads.begin(3, 9, image(5, 6, 20));
        assert_eq!(uploads.drop_client(3, Some(6)), []);
        assert_eq!(uploads.drop_client(3, Some(5)), [image(5, 6, 20)]);
        assert_eq!(uploads.refusal(3, 10), None);
        uploads.begin(3, 10, image(5, 7, 20));
        assert_eq!(uploads.drop_session(5), [image(5, 7, 20)]);
        assert_eq!(uploads.piece(3, 5, 10, PNG), Piece::Dropped { known: false });
    }

    // --- plan ------------------------------------------------------------

    #[test]
    fn an_attach_makes_the_directories_and_writes_its_file() {
        let (store, kept, referenced) = (store(), kept(&[]), ids(&[]));
        assert_eq!(
            plan(
                state(&store, &kept, &referenced),
                StoreEvent::Begin {
                    id: AttachmentId(1),
                    kind: Kind::Text,
                    bytes: 3
                },
                0
            ),
            Ok(vec![
                Step::MakeDirs {
                    root: "/c/attachments".into(),
                    dir: DIR.into()
                },
                Step::Create {
                    id: AttachmentId(1),
                    file: file(1)
                },
            ])
        );
    }

    /// Task 2.1 (design decision 4): a text up to `UPLOAD_LIMIT`, an image
    /// up to `IMAGE_LIMIT`, and a store up to `STORE_LIMIT`, each at its
    /// edge.
    #[test]
    fn a_begin_over_its_limit_or_past_a_full_store_is_refused() {
        let (store, referenced) = (store(), ids(&[]));
        let none = kept(&[]);
        let begin = |kind, bytes| StoreEvent::Begin {
            id: AttachmentId(1),
            kind,
            bytes,
        };
        let png = Kind::Image(ImageType::Png);
        for (kind, limit) in [(Kind::Text, UPLOAD_LIMIT as u64), (png, IMAGE_LIMIT as u64)] {
            assert_eq!(kind.limit(), limit);
            assert!(plan(state(&store, &none, &referenced), begin(kind, limit), 0).is_ok());
            let refused = plan(state(&store, &none, &referenced), begin(kind, limit + 1), 0);
            assert_eq!(refused, Err(Refusal::TooLong { kind, bytes: limit + 1 }));
        }
        assert_eq!(
            Refusal::TooLong { kind: Kind::Text, bytes: 6_291_456 }.to_string(),
            "the attached text is 6291456 bytes, over the limit of 5242880 (5 MiB)"
        );
        assert_eq!(
            Refusal::TooLong { kind: png, bytes: 5_242_881 }.to_string(),
            "the attached image is 5242881 bytes, over the limit of 5242880 (5 MiB)"
        );
        assert_eq!(STORE_LIMIT, 64 * 1024 * 1024);
        let full = kept(&[(1, STORE_LIMIT - 10)]);
        assert!(plan(state(&store, &full, &referenced), begin(png, 10), 0).is_ok());
        assert_eq!(
            plan(state(&store, &full, &referenced), begin(png, 11), 0),
            Err(Refusal::StoreFull { held: STORE_LIMIT - 10 })
        );
        assert_eq!(
            Refusal::StoreFull { held: 3 }.to_string(),
            "the conversation's attachments hold 3 bytes, and the limit is 67108864 (64 MiB)"
        );
    }

    #[test]
    fn a_relative_missing_or_unprivate_directory_refuses_attaches() {
        let (kept, referenced) = (kept(&[]), ids(&[]));
        let attach = StoreEvent::Begin {
            id: AttachmentId(1),
            kind: Kind::Text,
            bytes: 1,
        };
        let relative = Store { root: "att".into(), ..store() };
        assert!(matches!(
            plan(state(&relative, &kept, &referenced), attach, 0),
            Err(Refusal::NoStore { why }) if why.contains("isn't absolute")
        ));
        let none = Store::default();
        assert!(matches!(plan(state(&none, &kept, &referenced), attach, 0), Err(Refusal::NoStore { .. })));
        let store = store();
        let open = StoreState {
            private: Err("its mode is 0755; it must be 0700"),
            ..state(&store, &kept, &referenced)
        };
        let refused = plan(open, attach, 0);
        assert_eq!(
            refused.map_err(|refusal| refusal.to_string()),
            Err("the attachments directory /c/attachments isn't private: its mode is 0755; it must be 0700".into())
        );
    }

    #[test]
    fn a_change_removes_the_texts_nothing_references() {
        let store = store();
        // A prompt took 1 and 2 and was refused; 3 is a queued prompt's; 4
        // an entry's that was trimmed.
        let kept = kept(&[(1, 1), (2, 1), (3, 1), (4, 1)]);
        let referenced = ids(&[3]);
        assert_eq!(
            plan(state(&store, &kept, &referenced), StoreEvent::Changed, 0),
            Ok(vec![
                Step::Remove { id: AttachmentId(1), file: file(1) },
                Step::Remove { id: AttachmentId(2), file: file(2) },
                Step::Remove { id: AttachmentId(4), file: file(4) },
            ])
        );
        let all = ids(&[1, 2, 3, 4]);
        assert_eq!(plan(state(&store, &kept, &all), StoreEvent::Changed, 0), Ok(vec![]));
    }

    #[test]
    fn an_adoption_knows_the_referenced_texts_and_removes_the_orphans() {
        let store = store();
        let (none, referenced) = (kept(&[]), ids(&[2]));
        let listed = |name: &str, dir: bool| Listed {
            name: name.into(),
            dir,
            bytes: 5,
            modified: Some(1),
        };
        // 4 is an upload that was being sent when the old core went
        // (task 2.1): a partial file nothing references, removed.
        let listing = [
            listed("1", false),
            listed("2", false),
            listed("expires", false),
            listed("02", false),
            listed("3", true),
            listed("4", false),
        ];
        assert_eq!(
            plan(state(&store, &none, &referenced), StoreEvent::Adopted { listing: &listing }, 0),
            Ok(vec![
                Step::Know { id: AttachmentId(2), bytes: 5 },
                Step::Remove { id: AttachmentId(1), file: file(1) },
                Step::Remove { id: AttachmentId(4), file: file(4) },
            ])
        );
    }

    #[test]
    fn a_sessions_end_writes_its_marker_or_removes_it_with_0_days() {
        let (kept, referenced) = (kept(&[(1, 1)]), ids(&[1]));
        let store = store();
        assert_eq!(
            plan(state(&store, &kept, &referenced), StoreEvent::Ended, 100),
            Ok(vec![Step::Mark {
                file: format!("{DIR}/expires"),
                text: format!("{}\n", 100 + 14 * DAY)
            }])
        );
        let now = Store { keep_days: 0, ..store.clone() };
        assert_eq!(
            plan(state(&now, &kept, &referenced), StoreEvent::Ended, 100),
            Ok(vec![Step::RemoveDir { dir: DIR.into() }])
        );
        let none = Store::default();
        assert_eq!(plan(state(&none, &kept, &referenced), StoreEvent::Ended, 100), Ok(vec![]));
    }

    /// Decision 4 (refresh, task 2.6): an agent's exit isn't an event of
    /// the store's; only the session's record being dropped (`Ended`) is.
    /// So an exit, with 0 days too, leaves the store as it is: the shell
    /// plans nothing for it, and a `Changed` after it removes nothing the
    /// log still references.
    #[test]
    fn an_agents_exit_writes_no_marker_and_removes_nothing() {
        let store = Store { keep_days: 0, ..store() };
        let (kept, referenced) = (kept(&[(1, 1)]), ids(&[1]));
        assert_eq!(plan(state(&store, &kept, &referenced), StoreEvent::Changed, 100), Ok(vec![]));
        assert_eq!(
            plan(state(&store, &kept, &referenced), StoreEvent::Ended, 100),
            Ok(vec![Step::RemoveDir { dir: DIR.into() }])
        );
    }

    // --- the sweep -------------------------------------------------------

    #[test]
    fn a_sweep_removes_what_is_past_its_time_and_never_a_live_sessions() {
        let now = 100 * DAY;
        let found = |dir: &str, until: Option<u64>, newest| Found {
            dir: dir.into(),
            marker: until.map(|until| Marker { until, owner: None }),
            newest,
        };
        let dirs = [
            found("/a/past", Some(now - 1), Some(now)),
            found("/a/at", Some(now), None),
            found("/a/before", Some(now + 1), Some(0)),
            found("/a/old-unmarked", None, Some(now - 15 * DAY)),
            found("/a/new-unmarked", None, Some(now - 13 * DAY)),
            found("/a/unknown", None, None),
            found("/a/live", None, Some(0)),
        ];
        let live = BTreeSet::from(["/a/live".to_owned()]);
        assert_eq!(swept(&dirs, &live, Some("me"), now), ["/a/past", "/a/at", "/a/old-unmarked"]);
    }

    fn swept(found: &[Found], live: &BTreeSet<String>, own: Option<&str>, now: u64) -> Vec<String> {
        let removed = sweep(found, live, own, now).into_iter().map(|step| match step {
            Step::RemoveDir { dir } => dir,
            other => panic!("{other:?}"),
        });
        removed.collect()
    }

    /// `agents-sent-files`, decision 2, and the spec's "Two terminal servers
    /// and one directory": a store of sent files goes at its own core's next
    /// sweep when no session has it, and at another's only once it is old.
    #[test]
    fn a_store_of_sent_files_goes_at_its_own_cores_sweep_alone() {
        let now = 100 * DAY;
        let of = |dir: &str, owner: &str, newest| Found {
            dir: dir.into(),
            marker: parse_marker(&owned_marker(owner)),
            newest: Some(newest),
        };
        let dirs =
            [of("/a/left", "me", now), of("/a/live", "me", now), of("/a/theirs", "other", now), of("/a/old", "other", now - 15 * DAY)];
        let live = BTreeSet::from(["/a/live".to_owned()]);
        assert_eq!(swept(&dirs, &live, Some("me"), now), ["/a/left", "/a/old"]);
        // One that doesn't know all of its own sessions yet spares them.
        assert_eq!(swept(&dirs, &live, None, now), ["/a/old"]);
    }

    #[test]
    fn a_core_sweeps_the_default_directory_and_a_session_its_own() {
        assert_eq!(sweep_root(SweepAt::CoreStart { default: Some("/c/attachments") }), Some("/c/attachments"));
        assert_eq!(sweep_root(SweepAt::CoreStart { default: None }), None);
        assert_eq!(sweep_root(SweepAt::Session { root: "/srv/att" }), Some("/srv/att"));
        assert_eq!(sweep_root(SweepAt::Session { root: "" }), None);
    }
}
