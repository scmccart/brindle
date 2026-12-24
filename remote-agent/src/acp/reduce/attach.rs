//! A prompt's attachments in the reducer (OpenSpec change
//! `agents-prompt-context`, design decisions 5 and 6): where the session
//! keeps attached text, how a link's path is resolved, and the parts a
//! prompt is sent as.
//!
//! The store's own decisions (ids, bounds, what to remove and when) are the
//! core's (`server/core/attachments.rs`); here is what the session holds of
//! it, checkpointed with the session ([`Store`]), and the kept texts the
//! core's shell read for the prompts the session may send
//! ([`AgentSession::texts`](super::AgentSession)), which a checkpoint never
//! holds.

use std::collections::BTreeMap;

use brindle_transcript::{
    Attachment, AttachmentId, BadPlace, ImageType, MAX_ATTACHMENT_NAME, MAX_PATH, PROMPT_IMAGES, clean, clean_placed,
};

use super::super::forms::{PromptPart, PromptSupport};
use super::super::uri;
use super::Refused;

/// The largest kept text sent inside a prompt, to an agent that takes
/// embedded context (decision 2); a larger one is a link to its file.
pub const EMBED_LIMIT: u64 = 64 * 1024;

/// Where the session keeps attached text on the agent's host, and what a
/// link's path is resolved with (decision 1, 5). Small and bounded, so
/// every checkpoint record holds it whole (`agents-checkpoint-deltas`
/// decision 4); a checkpoint from before it reads as the default, a
/// session with no store.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Store {
    /// The attachments directory (absolute), with the store's directory
    /// `name` in it; empty while the session has none.
    pub root: String,
    /// The store's directory name, made once by the core's shell from the
    /// date and random bytes.
    pub name: String,
    /// The next attachment id, from 1, never reused.
    pub next: u64,
    /// How many days the store stays after the session ends.
    pub keep_days: u32,
    /// The home a link's `~` stands for, on the agent's host.
    pub home: Option<String>,
    /// Whether the agent's host reads paths as Windows does.
    pub windows: bool,
}

impl Store {
    /// The session's store directory, once it has one.
    pub fn dir(&self) -> Option<String> {
        (!self.root.is_empty() && !self.name.is_empty()).then(|| join(&self.root, &self.name, self.windows))
    }

    /// The file that keeps text `id`.
    pub fn file(&self, id: AttachmentId) -> Option<String> {
        self.dir().map(|dir| join(&dir, &id.0.to_string(), self.windows))
    }

    /// Takes the next id.
    pub fn take_id(&mut self) -> AttachmentId {
        let id = AttachmentId(self.next.max(1));
        self.next = id.0 + 1;
        id
    }
}

/// `name` in directory `dir`.
pub fn join(dir: &str, name: &str, windows: bool) -> String {
    let separator = if windows { '\\' } else { '/' };
    let dir = dir.trim_end_matches(|c| c == separator || (windows && c == '/'));
    format!("{dir}{separator}{name}")
}

/// Whether `path` is absolute on the agent's host.
pub fn absolute(path: &str, windows: bool) -> bool {
    if !windows {
        return path.starts_with('/');
    }
    let bytes = path.as_bytes();
    path.starts_with("\\\\")
        || path.starts_with("//")
        || (bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && matches!(bytes[2], b'\\' | b'/'))
}

/// A link's path as the agent is given it (decision 5): `~` and `~/…`
/// with the session's home, a relative path against the session's
/// directory, an absolute one as it is. `~` with no home stays as given.
pub fn resolve(path: &str, cwd: &str, home: Option<&str>, windows: bool) -> String {
    let tilde = path == "~" || path.starts_with("~/") || (windows && path.starts_with("~\\"));
    if tilde {
        return match home {
            Some(home) if path.len() > 2 => join(home, &path[2..], windows),
            Some(home) => home.to_owned(),
            None => path.to_owned(),
        };
    }
    if absolute(path, windows) {
        path.to_owned()
    } else {
        join(cwd, path, windows)
    }
}

/// A prompt part the reducer builds and hands to the dialect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Text(String),
    Link { uri: String, name: String },
    Embedded { uri: String, name: String, text: String },
    /// An image given whole, its bytes as base64 (`agents-prompt-images`,
    /// decision 5).
    Image { kind: ImageType, data: String },
}

impl Part {
    pub fn form(&self) -> PromptPart<'_> {
        match self {
            Self::Text(text) => PromptPart::Text(text),
            Self::Link { uri, name } => PromptPart::Link { uri, name },
            Self::Embedded { uri, name, text } => PromptPart::Embedded { uri, name, text },
            Self::Image { kind, data } => PromptPart::Image { kind: *kind, data },
        }
    }
}

/// What the core's shell read of the kept attachments a prompt names: the
/// texts as sent, the images as base64.
#[derive(Debug, Clone, Copy)]
pub struct Read<'a> {
    pub texts: &'a BTreeMap<AttachmentId, String>,
    pub images: &'a BTreeMap<AttachmentId, String>,
}

/// A prompt's parts (decision 6) and the kept attachments left out, which
/// were missing (`the attached text "NAME"`): the text first, then each attachment in
/// order; a link by its resolved path's URI; a kept text embedded, cleaned
/// (`agents-prompt-images`, decision 3), when the agent takes it and it is
/// at most [`EMBED_LIMIT`], else a link to its file; a kept image given
/// whole to an agent that takes images, else a link to its file
/// (`agents-prompt-images`, decision 5). One with a place in the text stands
/// there, between the text before it and the text after ([`interleaved`]).
pub fn parts(
    text: &str,
    attachments: &[Attachment],
    read: Read<'_>,
    store: &Store,
    cwd: &str,
    support: PromptSupport,
) -> (Vec<Part>, Vec<String>) {
    let (mut placed, mut after, mut missing) = (Vec::new(), Vec::new(), Vec::new());
    for attachment in attachments {
        match (part(attachment, read, store, cwd, support), attachment.at()) {
            (Ok(part), Some(at)) => placed.push((at, part)),
            (Ok(part), None) => after.push(part),
            (Err(what), _) => missing.push(what),
        }
    }
    let mut parts = interleaved(text, placed);
    parts.extend(after);
    (parts, missing)
}

/// `text` with each of `placed` at its place (OpenSpec change
/// `agents-prompt-paste-attachment`, decision 6): by place, two at one place
/// in the order given, and no empty piece of text between them. With none
/// placed it is the text alone, also when it is empty. A place that isn't in
/// the text, which neither a prompt taken nor a checkpoint read has, is the
/// text's end.
fn interleaved(text: &str, mut placed: Vec<(u64, Part)>) -> Vec<Part> {
    if placed.is_empty() {
        return vec![Part::Text(text.to_owned())];
    }
    placed.sort_by_key(|(at, _)| *at);
    let mut parts = Vec::with_capacity(2 * placed.len() + 1);
    let mut rest = text;
    let mut from = 0;
    for (at, part) in placed {
        let split = usize::try_from(at).ok().and_then(|at| rest.split_at_checked(at.checked_sub(from)?));
        let (before, after) = split.unwrap_or((rest, ""));
        if !before.is_empty() {
            parts.push(Part::Text(before.to_owned()));
        }
        parts.push(part);
        from += before.len();
        rest = after;
    }
    if !rest.is_empty() {
        parts.push(Part::Text(rest.to_owned()));
    }
    parts
}

/// The part `attachment` is sent as, or what is no longer kept (`the
/// attached text "NAME"`).
fn part(
    attachment: &Attachment,
    read: Read<'_>,
    store: &Store,
    cwd: &str,
    support: PromptSupport,
) -> Result<Part, String> {
    match attachment {
        Attachment::Link { path, name, .. } => {
            let path = resolve(path, cwd, store.home.as_deref(), store.windows);
            Ok(Part::Link {
                uri: uri::file(&path, store.windows),
                name: name.clone(),
            })
        }
        Attachment::Text { id, name, bytes, .. } => {
            let (Some(file), Some(kept)) = (store.file(*id), read.texts.get(id)) else {
                return Err(format!("the attached text {name:?}"));
            };
            let uri = uri::file(&file, store.windows);
            Ok(if support.embedded && *bytes <= EMBED_LIMIT {
                Part::Embedded {
                    uri,
                    name: name.clone(),
                    text: clean(kept),
                }
            } else {
                Part::Link { uri, name: name.clone() }
            })
        }
        Attachment::Image { id, name, kind, .. } => {
            let (Some(file), Some(data)) = (store.file(*id), read.images.get(id)) else {
                return Err(format!("the attached image {name:?}"));
            };
            Ok(if support.images {
                Part::Image {
                    kind: *kind,
                    data: data.clone(),
                }
            } else {
                Part::Link {
                    uri: uri::file(&file, store.windows),
                    name: name.clone(),
                }
            })
        }
    }
}

/// The bytes of the images `attachments` name, together: at most
/// [`PROMPT_IMAGES`] a prompt (`agents-prompt-images`, decision 4).
pub fn image_bytes(attachments: &[Attachment]) -> u64 {
    attachments.iter().map(Attachment::image_bytes).sum()
}

/// Whether `attachments` are within a prompt's image bound.
pub fn within_image_bound(attachments: &[Attachment]) -> Result<(), Refused> {
    let bytes = image_bytes(attachments);
    if bytes > PROMPT_IMAGES as u64 {
        return Err(Refused::TooManyImageBytes { bytes });
    }
    Ok(())
}

/// A prompt's text cleaned ([`clean_placed`]), with each of `attachments`
/// that has a place at the one it has in the cleaned text (OpenSpec change
/// `agents-prompt-paste-attachment`, decision 6). A place that isn't in the
/// text is refused.
pub fn placed(text: &str, attachments: Vec<Attachment>) -> Result<(String, Vec<Attachment>), Refused> {
    let places: Vec<u64> = attachments.iter().filter_map(Attachment::at).collect();
    let (text, places) = clean_placed(text, &places).map_err(|BadPlace { at }| Refused::BadPlace { at })?;
    let mut places = places.into_iter();
    let attachments = attachments
        .into_iter()
        .map(|attachment| match attachment.at() {
            Some(_) => attachment.placed(places.next()),
            None => attachment,
        })
        .collect();
    Ok((text, attachments))
}

/// A prompt's attachments cleaned as its text is (decision 2): each name
/// cleaned and cut to [`MAX_ATTACHMENT_NAME`] bytes, a link's path cleaned
/// and refused past [`MAX_PATH`], since a cut path would name another file.
/// Their places stay as [`placed`] gave them.
pub fn cleaned(attachments: Vec<Attachment>) -> Result<Vec<Attachment>, Refused> {
    attachments
        .into_iter()
        .map(|attachment| match attachment {
            Attachment::Link { path, name, at } => {
                let path = clean(&path);
                if path.len() > MAX_PATH {
                    return Err(Refused::PathTooLong { len: path.len() });
                }
                Ok(Attachment::Link { path, name: name_of(&name), at })
            }
            Attachment::Text { id, name, bytes, at } => Ok(Attachment::Text {
                id,
                name: name_of(&name),
                bytes,
                at,
            }),
            Attachment::Image { id, name, kind, bytes, at } => Ok(Attachment::Image {
                id,
                name: name_of(&name),
                kind,
                bytes,
                at,
            }),
        })
        .collect()
}

/// `name` cleaned and cut at a character boundary to
/// [`MAX_ATTACHMENT_NAME`] bytes.
pub fn name_of(name: &str) -> String {
    let mut name = clean(name);
    if name.len() > MAX_ATTACHMENT_NAME {
        let mut end = MAX_ATTACHMENT_NAME;
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        name.truncate(end);
    }
    name
}

/// The kept texts `attachments` name.
pub fn kept_ids(attachments: &[Attachment]) -> impl Iterator<Item = AttachmentId> + '_ {
    attachments.iter().filter_map(Attachment::kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        Store {
            root: "/home/u/.cache/brindle/attachments".into(),
            name: "20261128-ab12".into(),
            next: 1,
            keep_days: 14,
            home: Some("/home/u".into()),
            windows: false,
        }
    }

    fn text(id: u64, name: &str, bytes: u64) -> Attachment {
        Attachment::Text {
            id: AttachmentId(id),
            name: name.into(),
            bytes,
            at: None,
        }
    }

    fn link(path: &str) -> Attachment {
        Attachment::Link {
            path: path.into(),
            name: "n".into(),
            at: None,
        }
    }

    const EMBEDS: PromptSupport = PromptSupport {
        embedded: true,
        images: false,
    };

    const BOTH: PromptSupport = PromptSupport {
        embedded: true,
        images: true,
    };

    static NONE: BTreeMap<AttachmentId, String> = BTreeMap::new();

    /// The kept texts `texts`, no images.
    fn read(texts: &BTreeMap<AttachmentId, String>) -> Read<'_> {
        Read { texts, images: &NONE }
    }

    fn image(id: u64, kind: ImageType, bytes: u64) -> Attachment {
        Attachment::Image {
            id: AttachmentId(id),
            name: format!("shot{id}"),
            kind,
            bytes,
            at: None,
        }
    }

    /// Task 2.4: an image is given whole to an agent that takes images and
    /// is a link to its file for one that doesn't, in the attachments'
    /// order; a missing one is left out by name.
    #[test]
    fn an_image_is_image_content_or_a_link_by_what_the_agent_takes() {
        let texts = BTreeMap::from([(AttachmentId(2), "ok".to_owned())]);
        let images = BTreeMap::from([(AttachmentId(1), "iVBORw0K".to_owned()), (AttachmentId(3), "R0lG".to_owned())]);
        let read = Read { texts: &texts, images: &images };
        let attachments = [image(1, ImageType::Png, 6), text(2, "log", 2), link("a"), image(3, ImageType::Gif, 3)];
        let dir = "file:///home/u/.cache/brindle/attachments/20261128-ab12";
        let (parts, missing) = parts("look", &attachments, read, &store(), "/w", BOTH);
        assert_eq!(
            parts,
            [
                Part::Text("look".into()),
                Part::Image {
                    kind: ImageType::Png,
                    data: "iVBORw0K".into()
                },
                Part::Embedded {
                    uri: format!("{dir}/2"),
                    name: "log".into(),
                    text: "ok".into()
                },
                Part::Link {
                    uri: "file:///w/a".into(),
                    name: "n".into()
                },
                Part::Image {
                    kind: ImageType::Gif,
                    data: "R0lG".into()
                },
            ]
        );
        assert!(missing.is_empty());
        let (parts, _) = super::parts("look", &attachments, read, &store(), "/w", EMBEDS);
        assert_eq!(
            parts[1],
            Part::Link {
                uri: format!("{dir}/1"),
                name: "shot1".into()
            }
        );
        assert_eq!(
            parts[4],
            Part::Link {
                uri: format!("{dir}/3"),
                name: "shot3".into()
            }
        );
        let (parts, missing) = super::parts("look", &[image(4, ImageType::Png, 1)], read, &store(), "/w", BOTH);
        assert_eq!((parts.len(), missing.as_slice()), (1, &["the attached image \"shot4\"".to_owned()][..]));
    }

    /// Task 2.4 (design decision 3): a kept text is kept as sent and
    /// cleaned when it is embedded; linked, its file is the agent's to read.
    #[test]
    fn a_kept_text_is_cleaned_when_it_is_embedded() {
        let texts = BTreeMap::from([(AttachmentId(1), "a\u{1b}[31mb\u{7}\n".to_owned())]);
        let (parts, _) = parts("t", &[text(1, "log", 9)], read(&texts), &store(), "/w", EMBEDS);
        let Part::Embedded { text, .. } = &parts[1] else {
            panic!("not embedded: {parts:?}");
        };
        assert_eq!(*text, clean("a\u{1b}[31mb\u{7}\n"));
        assert!(!text.contains('\u{1b}') && !text.contains('\u{7}'), "{text:?}");
    }

    /// Task 2.4: a prompt's images together up to `PROMPT_IMAGES`, and one
    /// byte more refused.
    #[test]
    fn a_prompts_images_are_bounded_together() {
        let half = PROMPT_IMAGES as u64 / 2;
        let at = [image(1, ImageType::Png, half), text(3, "t", 99), image(2, ImageType::Jpeg, half)];
        assert_eq!(image_bytes(&at), PROMPT_IMAGES as u64);
        assert_eq!(within_image_bound(&at), Ok(()));
        let over = [image(1, ImageType::Png, half), image(2, ImageType::Jpeg, half + 1)];
        let refused = Refused::TooManyImageBytes {
            bytes: PROMPT_IMAGES as u64 + 1,
        };
        assert_eq!(within_image_bound(&over), Err(refused.clone()));
        assert_eq!(
            refused.to_string(),
            "the prompt's images are 8388609 bytes together, over the limit of 8388608 (8 MiB)"
        );
    }

    #[test]
    fn a_links_path_is_resolved_with_home_and_the_sessions_directory() {
        let home = Some("/home/u");
        assert_eq!(resolve("~", "/w", home, false), "/home/u");
        assert_eq!(resolve("~/a.rs", "/w", home, false), "/home/u/a.rs");
        assert_eq!(resolve("src/a.rs", "/w", home, false), "/w/src/a.rs");
        assert_eq!(resolve("src/a.rs", "/w/", home, false), "/w/src/a.rs");
        assert_eq!(resolve("/etc/hosts", "/w", home, false), "/etc/hosts");
        assert_eq!(resolve("~/a", "/w", None, false), "~/a");
        // `~user` is a relative name here, as the agent would read it.
        assert_eq!(resolve("~bob/a", "/w", home, false), "/w/~bob/a");
        let home = Some("C:\\Users\\u");
        assert_eq!(resolve("~\\a.rs", "C:\\w", home, true), "C:\\Users\\u\\a.rs");
        assert_eq!(resolve("~/a.rs", "C:\\w", home, true), "C:\\Users\\u\\a.rs");
        assert_eq!(resolve("src\\a.rs", "C:\\w\\", home, true), "C:\\w\\src\\a.rs");
        assert_eq!(resolve("D:\\a.rs", "C:\\w", home, true), "D:\\a.rs");
        assert_eq!(resolve("d:/a.rs", "C:\\w", home, true), "d:/a.rs");
        assert_eq!(resolve("\\\\srv\\s\\a", "C:\\w", home, true), "\\\\srv\\s\\a");
        // A drive-relative path isn't absolute.
        assert_eq!(resolve("D:a.rs", "C:\\w", home, true), "C:\\w\\D:a.rs");
    }

    #[test]
    fn a_stores_files_are_named_by_id_in_its_directory() {
        let mut store = store();
        assert_eq!(store.dir().as_deref(), Some("/home/u/.cache/brindle/attachments/20261128-ab12"));
        assert_eq!(store.take_id(), AttachmentId(1));
        assert_eq!(store.take_id(), AttachmentId(2));
        assert_eq!(store.file(AttachmentId(2)).as_deref(), Some("/home/u/.cache/brindle/attachments/20261128-ab12/2"));
        // An id is never 0, even from a store from before ids.
        let mut old = Store::default();
        assert_eq!(old.take_id(), AttachmentId(1));
        assert_eq!(old.dir(), None);
        assert_eq!(old.file(AttachmentId(1)), None);
        let windows = Store {
            root: "C:\\Users\\u\\AppData\\Local\\brindle\\cache\\attachments\\".into(),
            windows: true,
            ..store
        };
        assert_eq!(
            windows.file(AttachmentId(3)).as_deref(),
            Some("C:\\Users\\u\\AppData\\Local\\brindle\\cache\\attachments\\20261128-ab12\\3")
        );
    }

    #[test]
    fn a_prompts_parts_are_its_text_then_each_attachment_in_order() {
        let texts = BTreeMap::from([(AttachmentId(1), "ok\n".to_owned()), (AttachmentId(2), "x".repeat(70_000))]);
        let attachments = [text(1, "cargo test", 3), link("src/a b.rs"), text(2, "big", 70_000)];
        let (parts, missing) = parts("why?", &attachments, read(&texts), &store(), "/w", EMBEDS);
        let dir = "file:///home/u/.cache/brindle/attachments/20261128-ab12";
        assert_eq!(
            parts,
            [
                Part::Text("why?".into()),
                Part::Embedded {
                    uri: format!("{dir}/1"),
                    name: "cargo test".into(),
                    text: "ok\n".into()
                },
                Part::Link {
                    uri: "file:///w/src/a%20b.rs".into(),
                    name: "n".into()
                },
                Part::Link {
                    uri: format!("{dir}/2"),
                    name: "big".into()
                },
            ]
        );
        assert!(missing.is_empty());
    }

    #[test]
    fn a_text_of_the_embed_limit_is_embedded_and_one_byte_more_is_linked() {
        let at = "a".repeat(EMBED_LIMIT as usize);
        let over = "a".repeat(EMBED_LIMIT as usize + 1);
        let texts = BTreeMap::from([(AttachmentId(1), at), (AttachmentId(2), over)]);
        let attachments = [text(1, "at", EMBED_LIMIT), text(2, "over", EMBED_LIMIT + 1)];
        let (parts, _) = parts("t", &attachments, read(&texts), &store(), "/w", EMBEDS);
        assert!(matches!(parts[1], Part::Embedded { .. }));
        assert!(matches!(parts[2], Part::Link { .. }));
    }

    #[test]
    fn an_agent_without_embedded_context_gets_a_link_to_each_kept_text() {
        let texts = BTreeMap::from([(AttachmentId(1), "ok".to_owned())]);
        let (parts, _) = parts("t", &[text(1, "small", 2)], read(&texts), &store(), "/w", PromptSupport::default());
        assert_eq!(
            parts[1],
            Part::Link {
                uri: "file:///home/u/.cache/brindle/attachments/20261128-ab12/1".into(),
                name: "small".into()
            }
        );
    }

    #[test]
    fn a_missing_text_is_left_out_by_name() {
        let attachments = [text(1, "gone", 2), link("a")];
        let (parts, missing) = parts("t", &attachments, read(&NONE), &store(), "/w", EMBEDS);
        assert_eq!(parts.len(), 2);
        assert_eq!(missing, ["the attached text \"gone\""]);
        // And with no store at all.
        let texts = BTreeMap::from([(AttachmentId(1), "ok".to_owned())]);
        let (parts, missing) = super::parts("t", &attachments, read(&texts), &Store::default(), "/w", EMBEDS);
        assert_eq!((parts.len(), missing.as_slice()), (2, &["the attached text \"gone\"".to_owned()][..]));
    }

    /// OpenSpec change `agents-prompt-paste-attachment`, task 3.2: each
    /// placed attachment stands at its place, by place and then in the
    /// list's order, no empty text between them, and the unplaced follow.
    #[test]
    fn a_placed_attachment_splits_the_text_at_its_place() {
        let texts = BTreeMap::from([(AttachmentId(1), "1\n".to_owned()), (AttachmentId(2), "2\n".to_owned())]);
        let shape = |text: &str, attachments: &[Attachment]| {
            let (parts, missing) = parts(text, attachments, read(&texts), &store(), "/w", EMBEDS);
            assert!(missing.is_empty());
            let word = |part: &Part| match part {
                Part::Text(text) => format!("{text:?}"),
                Part::Link { uri, .. } => uri.rsplit('/').next().unwrap_or_default().to_owned(),
                Part::Embedded { name, .. } => name.clone(),
                Part::Image { kind, .. } => kind.to_string(),
            };
            parts.iter().map(word).collect::<Vec<_>>()
        };
        let a = |at| text(1, "a", 2).placed(Some(at));
        let b = |at| text(2, "b", 2).placed(Some(at));
        let look = "look at  and fix it";
        assert_eq!(shape(look, &[a(8)]), ["\"look at \"", "a", "\" and fix it\""]);
        assert_eq!(shape(look, &[a(0)]), ["a", "\"look at  and fix it\""]);
        assert_eq!(shape(look, &[a(19)]), ["\"look at  and fix it\"", "a"]);
        // By place, whatever the list's order; at one place, the list's.
        assert_eq!(shape(look, &[a(19), b(8)]), ["\"look at \"", "b", "\" and fix it\"", "a"]);
        assert_eq!(shape(look, &[b(8), a(8)]), ["\"look at \"", "b", "a", "\" and fix it\""]);
        // The unplaced after the text, in the list's order.
        assert_eq!(
            shape("see  here", &[link("x.rs"), a(4), link("y.rs")]),
            ["\"see \"", "a", "\" here\"", "x.rs", "y.rs"]
        );
        // Nothing but the attachment, and text of more than one byte a
        // character.
        assert_eq!(shape("", &[a(0)]), ["a"]);
        assert_eq!(shape("é🦀", &[a(2)]), ["\"é\"", "a", "\"🦀\""]);
        // A place no prompt taken has is the text's end.
        assert_eq!(shape("é b", &[a(1), b(2)]), ["\"é b\"", "a", "b"]);
        assert_eq!(shape("hi", &[a(1), b(u64::MAX)]), ["\"h\"", "a", "\"i\"", "b"]);
    }

    /// The same task: a gone placed attachment leaves the text whole, and
    /// the gone are named in the list's order.
    #[test]
    fn a_gone_placed_attachment_leaves_its_text_joined() {
        let texts = BTreeMap::from([(AttachmentId(2), "2\n".to_owned())]);
        let gone = |id, name, at| text(id, name, 2).placed(Some(at));
        let look = "look at  and fix it";
        let (only, missing) = parts(look, &[gone(1, "a", 8)], read(&texts), &store(), "/w", EMBEDS);
        assert_eq!((only, missing), (vec![Part::Text(look.into())], vec!["the attached text \"a\"".to_owned()]));
        let kept = text(2, "b", 2).placed(Some(8));
        let attachments = [gone(3, "c", 19), kept, gone(1, "a", 4)];
        let (some, missing) = parts(look, &attachments, read(&texts), &store(), "/w", PromptSupport::default());
        assert_eq!(some.len(), 3);
        assert_eq!((&some[0], &some[2]), (&Part::Text("look at ".into()), &Part::Text(" and fix it".into())));
        assert!(matches!(&some[1], Part::Link { name, .. } if name == "b"));
        assert_eq!(missing, ["the attached text \"c\"", "the attached text \"a\""]);
        // With no text, a prompt still has a part.
        let (none, _) = parts("", &[gone(1, "a", 0)], read(&texts), &store(), "/w", EMBEDS);
        assert_eq!(none, [Part::Text(String::new())]);
    }

    // --- through the reducer -------------------------------------------

    use brindle_remote_protocol::serde_json::{Value, json};
    use brindle_transcript::{Entry, EntryId, HoldReason, NoticeLevel, Slot, StopReason};

    use super::super::harness::{Agent, result};
    use crate::acp::limits::{LARGEST_PROMPT_LINE, MAX_PROMPT};
    use super::super::{Command, Refused};

    /// Ready in `s1` with `capabilities`, its store set at the spawn as the
    /// core's shell sets it.
    fn ready_with(capabilities: Value) -> Agent {
        let mut agent = Agent::in_dir("/w");
        agent.s.store = store();
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1, "agentCapabilities": capabilities})));
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        agent
    }

    fn embeds() -> Agent {
        ready_with(json!({"promptCapabilities": {"embeddedContext": true}}))
    }

    fn say(agent: &mut Agent, text: &str, attachments: Vec<Attachment>) -> Option<Result<(), Refused>> {
        agent
            .cmd(Command::Prompt {
                text: text.into(),
                attachments,
            })
            .reply
    }

    fn kept(agent: &mut Agent, id: u64, text: &str) -> Attachment {
        agent.s.texts.insert(AttachmentId(id), text.into());
        self::text(id, &format!("t{id}"), text.len() as u64)
    }

    #[test]
    fn a_prompt_is_sent_with_its_parts_and_logged_with_its_references() {
        let mut agent = embeds();
        let small = kept(&mut agent, 1, "ok\n");
        assert_eq!(say(&mut agent, "why?", vec![small.clone(), link("~/a.rs")]), Some(Ok(())));
        let prompt = &agent.last("session/prompt")["params"]["prompt"];
        assert_eq!(
            *prompt,
            json!([
                {"type": "text", "text": "why?"},
                {"type": "resource", "resource": {"uri": "file:///home/u/.cache/brindle/attachments/20261128-ab12/1", "mimeType": "text/plain", "text": "ok\n"}},
                {"type": "resource_link", "uri": "file:///home/u/a.rs", "name": "n"},
            ])
        );
        // The log keeps the path as given.
        assert_eq!(
            agent.entries(),
            [Entry::User {
                text: "why?".into(),
                attachments: vec![small, link("~/a.rs")],
                point: None,
                steered: false,
            }]
        );
    }

    /// `agents-air-extensions` decision 13: `AGENT_RETRY` sends a user
    /// entry's text and attachments again as a new entry, built at send
    /// time, and the new entry is one more reference to the kept text.
    #[test]
    fn a_retry_sends_the_entry_again_with_its_attachments() {
        let mut agent = embeds();
        let small = kept(&mut agent, 1, "ok\n");
        say(&mut agent, "why?", vec![small.clone(), link("~/a.rs")]);
        let first = agent.last("session/prompt")["params"]["prompt"].clone();
        let id = agent.last("session/prompt")["id"].as_u64().expect("an id");
        agent.feed(&result(id, json!({"stopReason": "end_turn"})));
        let entry = agent.s.transcript().entries().next().map(|(id, _)| id).expect("an entry");
        assert_eq!(agent.s.entry_texts(entry), [AttachmentId(1)]);
        let out = agent.cmd(Command::Retry { entry });
        assert_eq!(out.reply, Some(Ok(())));
        assert_eq!(agent.last("session/prompt")["params"]["prompt"], first);
        let users: Vec<Entry> =
            agent.entries().into_iter().filter(|held| matches!(held, Entry::User { .. })).collect();
        assert_eq!(users.len(), 2);
        assert_eq!(users[0], users[1]);
        assert!(agent.s.referenced().contains(&AttachmentId(1)));
        assert_eq!(
            agent
                .entries()
                .iter()
                .filter(|held| kept_ids(held.attachments()).any(|kept| kept == AttachmentId(1)))
                .count(),
            2
        );
    }

    /// Each refusal says why, and sends nothing.
    #[test]
    fn a_retry_is_refused_unless_a_user_entry_can_be_sent_now() {
        let mut agent = embeds();
        say(&mut agent, "first", Vec::new());
        let user = agent.s.transcript().entries().next().map(|(id, _)| id).expect("an entry");
        let sent = agent.sent.len();
        // A turn runs.
        assert_eq!(agent.cmd(Command::Retry { entry: user }).reply, Some(Err(Refused::TurnRunning)));
        let id = agent.last("session/prompt")["id"].as_u64().expect("an id");
        agent.feed(&super::super::harness::said("Done."));
        agent.feed(&result(id, json!({"stopReason": "end_turn"})));
        // Not a user entry, and an entry the log doesn't hold.
        let (reply_entry, _) = agent.last_entry();
        for entry in [reply_entry, EntryId(99)] {
            let refused = agent.cmd(Command::Retry { entry }).reply;
            assert_eq!(refused, Some(Err(Refused::NotAPrompt { entry })));
        }
        assert_eq!(Refused::NotAPrompt { entry: EntryId(99) }.to_string(), "entry 99 isn't a prompt the log holds");
        // The agent isn't ready.
        agent.exit();
        assert_eq!(agent.cmd(Command::Retry { entry: user }).reply, Some(Err(Refused::Exited)));
        assert_eq!(agent.sent.len(), sent, "a refused retry sends nothing");
    }

    #[test]
    fn a_retry_is_refused_while_a_prompt_waits() {
        let mut agent = embeds();
        say(&mut agent, "first", Vec::new());
        let user = agent.s.transcript().entries().next().map(|(id, _)| id).expect("an entry");
        say(&mut agent, "next", Vec::new());
        let id = agent.last("session/prompt")["id"].as_u64().expect("an id");
        // Cancelled, the waiting prompt is held.
        agent.feed(&result(id, json!({"stopReason": "refusal"})));
        assert!(matches!(agent.s.transcript().slot(), Slot::Held { .. }));
        assert_eq!(agent.cmd(Command::Retry { entry: user }).reply, Some(Err(Refused::AlreadyQueued)));
    }

    fn sees() -> Agent {
        ready_with(json!({"promptCapabilities": {"embeddedContext": true, "image": true}}))
    }

    fn kept_image(agent: &mut Agent, id: u64, kind: ImageType, bytes: u64) -> Attachment {
        let data = "A".repeat(crate::acp::base64::encoded_len(bytes as usize));
        agent.s.images.insert(AttachmentId(id), data);
        image(id, kind, bytes)
    }

    /// Task 2.4: an image goes as `image` content to an agent that takes
    /// images and as a link to one that doesn't; the log keeps the
    /// reference alone.
    #[test]
    fn a_prompts_image_goes_as_an_image_or_a_link() {
        let mut agent = sees();
        let shot = kept_image(&mut agent, 1, ImageType::Png, 3);
        assert_eq!(say(&mut agent, "what is this?", vec![shot.clone()]), Some(Ok(())));
        assert_eq!(
            agent.last("session/prompt")["params"]["prompt"][1],
            json!({"type": "image", "data": "AAAA", "mimeType": "image/png"})
        );
        assert_eq!(
            agent.entries(),
            [Entry::User {
                text: "what is this?".into(),
                attachments: vec![shot.clone()],
                point: None,
                steered: false,
            }]
        );
        let mut agent = embeds();
        let shot = kept_image(&mut agent, 1, ImageType::Png, 3);
        say(&mut agent, "t", vec![shot]);
        assert_eq!(
            agent.last("session/prompt")["params"]["prompt"][1],
            json!({"type": "resource_link", "uri": "file:///home/u/.cache/brindle/attachments/20261128-ab12/1", "name": "shot1"})
        );
    }

    /// Task 2.4: a prompt past the image bound is refused before anything
    /// is logged or queued, while a turn runs too.
    #[test]
    fn a_prompt_past_the_image_bound_is_refused_before_it_is_logged_or_queued() {
        let half = PROMPT_IMAGES as u64 / 2;
        let mut agent = sees();
        let one = kept_image(&mut agent, 1, ImageType::Png, half);
        let two = kept_image(&mut agent, 2, ImageType::Webp, half + 1);
        let refused = Refused::TooManyImageBytes {
            bytes: PROMPT_IMAGES as u64 + 1,
        };
        assert_eq!(say(&mut agent, "t", vec![one.clone(), two.clone()]), Some(Err(refused.clone())));
        assert!(agent.entries().is_empty());
        agent.turn("one");
        let before = agent.entries();
        assert_eq!(say(&mut agent, "two", vec![one, two]), Some(Err(refused)));
        assert_eq!((*agent.slot() == Slot::Empty, agent.entries()), (true, before));
        // Refused before readiness: an agent that isn't ready says the bound.
        let mut idle = Agent::new();
        let big = image(1, ImageType::Png, PROMPT_IMAGES as u64 + 1);
        assert!(matches!(say(&mut idle, "t", vec![big]), Some(Err(Refused::TooManyImageBytes { .. }))));
    }

    /// Task 2.4 (design decision 4): a prompt at every bound (its text the
    /// most there may be, of characters JSON escapes; 8 MiB of images; six
    /// embedded texts of controls, which cleaning makes three times as
    /// long) is one line under 13 MiB.
    #[test]
    fn a_prompt_at_every_bound_is_a_line_under_13_mib() {
        let mut agent = sees();
        let half = PROMPT_IMAGES as u64 / 2;
        let mut attachments = vec![
            kept_image(&mut agent, 1, ImageType::Png, half),
            kept_image(&mut agent, 2, ImageType::Jpeg, half),
        ];
        let controls = "\u{1}".repeat(EMBED_LIMIT as usize);
        for id in 3..=8 {
            attachments.push(kept(&mut agent, id, &controls));
        }
        let text = "\"".repeat(MAX_PROMPT);
        let out = agent.cmd(Command::Prompt { text, attachments });
        assert_eq!(out.reply, Some(Ok(())));
        let line = out.stdin.len();
        assert!(line > 12 * 1024 * 1024 && line < 13 * 1024 * 1024, "{line}");
        let prompt = &agent.last("session/prompt")["params"]["prompt"];
        assert_eq!(prompt.as_array().map(Vec::len), Some(9));
        assert_eq!(prompt[8]["type"], "resource");
        // Each with a place in the text, which it splits into nine pieces
        // (OpenSpec change `agents-prompt-paste-attachment`): still within
        // the bound the holder's queue is measured by.
        let Some(Entry::User { text, attachments, .. }) = agent.entries().pop() else {
            panic!("no user entry");
        };
        let mut placed = sees();
        placed.s.texts = agent.s.texts.clone();
        placed.s.images = agent.s.images.clone();
        let attachments = attachments.into_iter().zip(1..).map(|(at, n)| at.placed(Some(n * 1000))).collect();
        let out = placed.cmd(Command::Prompt { text, attachments });
        assert_eq!(out.reply, Some(Ok(())));
        let prompt = &placed.last("session/prompt")["params"]["prompt"];
        assert_eq!(prompt.as_array().map(Vec::len), Some(17));
        assert!(out.stdin.len() > line && out.stdin.len() <= LARGEST_PROMPT_LINE, "{}", out.stdin.len());
    }

    /// OpenSpec change `agents-prompt-paste-attachment`, tasks 3.1 and 3.2:
    /// a placed prompt reaches the agent as blocks in order, embedded or as
    /// a link by what the agent takes and the text's size, and its entry
    /// keeps the place, moved over a control character.
    #[test]
    fn a_placed_prompt_is_sent_in_order_and_logged_with_its_place() {
        let file = "file:///home/u/.cache/brindle/attachments/20261128-ab12/1";
        let (before, after) = (json!({"type": "text", "text": "look at "}), json!({"type": "text", "text": " and fix it"}));
        let linked = json!({"type": "resource_link", "uri": file, "name": "t1"});
        let embedded = |text: &str| {
            json!({"type": "resource", "resource": {"uri": file, "mimeType": "text/plain", "text": text}})
        };
        let long = "x".repeat(EMBED_LIMIT as usize + 1);
        for (mut agent, text, block) in [
            (embeds(), "1\n2\n", embedded("1\n2\n")),
            (ready_with(json!({})), "1\n2\n", linked.clone()),
            (embeds(), long.as_str(), linked),
        ] {
            let pasted = kept(&mut agent, 1, text).placed(Some(8));
            assert_eq!(say(&mut agent, "look at  and fix it", vec![pasted.clone()]), Some(Ok(())));
            assert_eq!(agent.last("session/prompt")["params"]["prompt"], json!([before, block, after]));
            let entries = agent.entries();
            assert!(matches!(&entries[..], [Entry::User { text, attachments, .. }]
                if text == "look at  and fix it" && *attachments == [pasted]));
        }
        // The spec's "A control character before the place".
        let mut agent = embeds();
        let pasted = kept(&mut agent, 1, "ok");
        say(&mut agent, "a\u{1}b ", vec![link("x"), pasted.clone().placed(Some(4))]);
        let Some(Entry::User { text, attachments, .. }) = agent.entries().pop() else {
            panic!("no user entry");
        };
        assert_eq!((text.as_str(), attachments), ("a\u{fffd}b ", vec![link("x"), pasted.placed(Some(6))]));
    }

    /// Task 3.1: a place past the text, or inside a character, is refused
    /// before anything is queued or sent; the text's own bound doesn't count
    /// a place.
    #[test]
    fn a_place_outside_the_text_is_refused_with_the_log_and_slot_unchanged() {
        let mut agent = embeds();
        let pasted = kept(&mut agent, 1, "ok");
        let sent = agent.sent.len();
        for (text, at) in [("hi", 9), ("é", 1)] {
            let refused = Refused::BadPlace { at };
            assert_eq!(refused.to_string(), format!("an attachment's place {at} isn't in the prompt's text"));
            assert_eq!(say(&mut agent, text, vec![pasted.clone().placed(Some(at))]), Some(Err(refused)));
            assert!(agent.entries().is_empty() && *agent.slot() == Slot::Empty);
        }
        assert_eq!(agent.sent.len(), sent, "nothing is sent");
        agent.turn("one");
        let (sent, entries) = (agent.sent.len(), agent.entries());
        assert_eq!(say(&mut agent, "hi", vec![pasted.clone().placed(Some(3))]), Some(Err(Refused::BadPlace { at: 3 })));
        assert_eq!((agent.sent.len(), agent.entries(), agent.slot()), (sent, entries, &Slot::Empty));
        let most = "x".repeat(MAX_PROMPT);
        let end = Some(MAX_PROMPT as u64);
        let over = say(&mut agent, &format!("{most}x"), vec![pasted.clone().placed(end)]);
        assert_eq!(over, Some(Err(Refused::TooLong { len: MAX_PROMPT + 1 })));
        assert_eq!(say(&mut agent, &most, vec![pasted.placed(end)]), Some(Ok(())));
    }

    /// Task 3.1: a placed prompt waits, is held and is sent again with its
    /// place, and so is one an answered turn sends, and a retry.
    #[test]
    fn a_queued_prompt_keeps_its_places_until_it_is_sent() {
        let mut agent = embeds();
        let id = agent.turn("one");
        let pasted = kept(&mut agent, 1, "ok").placed(Some(8));
        let (text, attachments) = ("look at  and fix it", vec![pasted, link("b")]);
        assert_eq!(say(&mut agent, text, attachments.clone()), Some(Ok(())));
        assert_eq!(*agent.slot(), Slot::Waiting { text: text.into(), attachments: attachments.clone() });
        agent.cmd(Command::Cancel);
        agent.end(id, "cancelled");
        let held = Slot::Held { text: text.into(), reason: HoldReason::Cancelled, attachments: attachments.clone() };
        assert_eq!(*agent.slot(), held);
        assert_eq!(agent.cmd(Command::Resend).reply, Some(Ok(())));
        let blocks = agent.last("session/prompt")["params"]["prompt"].clone();
        let shape = |prompt: &Value| -> Vec<Value> {
            prompt.as_array().into_iter().flatten().map(|part| part["type"].clone()).collect()
        };
        assert_eq!(shape(&blocks), ["text", "resource", "text", "resource_link"]);
        assert_eq!((&blocks[0]["text"], &blocks[2]["text"]), (&json!("look at "), &json!(" and fix it")));
        let (entry, held) = agent.last_entry();
        assert!(matches!(held, Entry::User { attachments: kept, .. } if kept == attachments));
        let id = agent.last("session/prompt")["id"].as_u64().expect("an id");
        agent.end(id, "end_turn");
        assert_eq!(agent.cmd(Command::Retry { entry }).reply, Some(Ok(())));
        assert_eq!(agent.last("session/prompt")["params"]["prompt"], blocks);
    }

    #[test]
    fn an_agent_without_embedded_context_is_sent_a_link_to_a_small_text() {
        let mut agent = ready_with(json!({}));
        let small = kept(&mut agent, 1, "ok");
        say(&mut agent, "t", vec![small]);
        assert_eq!(
            agent.last("session/prompt")["params"]["prompt"][1],
            json!({"type": "resource_link", "uri": "file:///home/u/.cache/brindle/attachments/20261128-ab12/1", "name": "t1"})
        );
    }

    #[test]
    fn a_ninth_attachment_is_refused_before_anything_else() {
        let mut agent = Agent::new();
        let out = agent.cmd(Command::Prompt {
            text: "t".into(),
            attachments: vec![link("a"); 9],
        });
        assert_eq!(out.reply, Some(Err(Refused::TooManyAttachments { count: 9 })));
        assert_eq!(
            Refused::TooManyAttachments { count: 9 }.to_string(),
            "a prompt takes at most 8 attachments, not 9"
        );
        let mut agent = embeds();
        assert_eq!(say(&mut agent, "t", vec![link("a"); 8]), Some(Ok(())));
    }

    #[test]
    fn names_are_cleaned_and_cut_and_a_long_path_is_refused() {
        let mut agent = embeds();
        let named = Attachment::Link {
            path: "a\u{1b}b".into(),
            name: format!("x\u{7}{}", "é".repeat(200)),
            at: None,
        };
        assert_eq!(say(&mut agent, "t", vec![named]), Some(Ok(())));
        let Some(Entry::User { attachments, .. }) = agent.entries().pop() else {
            panic!("no user entry");
        };
        let Attachment::Link { path, name, .. } = &attachments[0] else {
            panic!("not a link");
        };
        assert_eq!(path, "a\u{fffd}b");
        assert!(name.starts_with("x\u{fffd}") && name.len() <= MAX_ATTACHMENT_NAME, "{name}");
        let long = Attachment::Link {
            path: "/".repeat(MAX_PATH + 1),
            name: "n".into(),
            at: None,
        };
        let mut agent = embeds();
        assert_eq!(say(&mut agent, "t", vec![long]), Some(Err(Refused::PathTooLong { len: MAX_PATH + 1 })));
        assert!(agent.entries().is_empty());
    }

    #[test]
    fn a_queued_prompt_keeps_its_attachments_waiting_held_and_sent_again() {
        let mut agent = embeds();
        let id = agent.turn("one");
        let small = kept(&mut agent, 1, "ok");
        assert_eq!(say(&mut agent, "two", vec![small.clone(), link("b")]), Some(Ok(())));
        assert_eq!(*agent.slot(), Slot::Waiting { text: "two".into(), attachments: vec![small.clone(), link("b")] });
        // Cancelled: held with them.
        agent.cmd(Command::Cancel);
        agent.end(id, "cancelled");
        assert_eq!(
            *agent.slot(),
            Slot::Held {
                text: "two".into(),
                reason: HoldReason::Cancelled,
                attachments: vec![small.clone(), link("b")]
            }
        );
        // Sent again: the parts are built then.
        assert_eq!(agent.cmd(Command::Resend).reply, Some(Ok(())));
        let prompt = &agent.last("session/prompt")["params"]["prompt"];
        assert_eq!(prompt[0]["text"], "two");
        assert_eq!(prompt[1]["type"], "resource");
        assert_eq!(prompt[2]["uri"], "file:///w/b");
        assert!(matches!(agent.entries().last(), Some(Entry::User { attachments, .. }) if attachments.len() == 2));
    }

    #[test]
    fn a_waiting_prompt_goes_with_its_attachments_when_the_turn_ends() {
        let mut agent = embeds();
        let id = agent.turn("one");
        let small = kept(&mut agent, 1, "ok");
        say(&mut agent, "two", vec![small]);
        agent.end(id, "end_turn");
        assert_eq!(*agent.slot(), Slot::Empty);
        let prompt = &agent.last("session/prompt")["params"]["prompt"];
        assert_eq!((prompt[0]["text"].clone(), prompt[1]["resource"]["text"].clone()), (json!("two"), json!("ok")));
        let _ = StopReason::EndTurn;
    }

    #[test]
    fn a_discarded_prompt_takes_its_attachments_with_it() {
        let mut agent = embeds();
        agent.turn("one");
        let small = kept(&mut agent, 1, "ok");
        say(&mut agent, "two", vec![small]);
        assert_eq!(agent.cmd(Command::Unqueue).reply, Some(Ok(())));
        assert_eq!(*agent.slot(), Slot::Empty);
        assert!(agent.s.slot_texts().is_empty());
    }

    #[test]
    fn a_missing_text_is_left_out_with_a_warning_naming_it() {
        let mut agent = embeds();
        let gone = text(4, "cargo test", 10);
        assert_eq!(say(&mut agent, "why?", vec![gone.clone()]), Some(Ok(())));
        assert_eq!(agent.last("session/prompt")["params"]["prompt"].as_array().map(Vec::len), Some(1));
        // The entry keeps its reference; the notice says it went without.
        let entries = agent.entries();
        assert!(matches!(&entries[0], Entry::User { attachments, .. } if *attachments == [gone]));
        assert!(matches!(
            &entries[1],
            Entry::Notice { level: NoticeLevel::Warning, text, .. } if text.contains("\"cargo test\" is no longer kept")
        ));
    }

    #[test]
    fn a_session_start_names_the_store_to_an_agent_that_takes_more_directories() {
        let dir = "/home/u/.cache/brindle/attachments/20261128-ab12";
        let agent = ready_with(json!({"sessionCapabilities": {"additionalDirectories": {}}}));
        assert_eq!(agent.last("session/new")["params"]["additionalDirectories"], json!([dir]));
        // Not to one that doesn't, nor without a store.
        let agent = embeds();
        assert!(agent.last("session/new")["params"].get("additionalDirectories").is_none());
        let mut agent = Agent::new();
        agent.spawned();
        agent.feed(&result(1, json!({"protocolVersion": 1, "agentCapabilities": {"sessionCapabilities": {"additionalDirectories": {}}}})));
        assert!(agent.last("session/new")["params"].get("additionalDirectories").is_none());
    }

    /// Task 2.6: a continued agent's `initialize` says again what its
    /// prompts take, so a text embedded for one agent goes as a link to
    /// the next, with the same store.
    #[test]
    fn a_continued_agents_prompt_support_is_its_own() {
        let mut agent = ready_with(json!({"promptCapabilities": {"embeddedContext": true}, "sessionCapabilities": {"resume": {}}}));
        let first = kept(&mut agent, 1, "ok");
        say(&mut agent, "one", vec![first.clone()]);
        assert_eq!(agent.last("session/prompt")["params"]["prompt"][1]["type"], "resource");
        let id = agent.last("session/prompt")["id"].as_u64().expect("an id");
        agent.end(id, "end_turn");
        agent.exit();

        let id = agent.restart();
        agent.feed(&super::super::harness::initialized(id, json!({"sessionCapabilities": {"resume": {}}})));
        agent.feed(&result(id + 1, json!({})));
        assert_eq!(say(&mut agent, "two", vec![first]), Some(Ok(())));
        assert_eq!(
            agent.last("session/prompt")["params"]["prompt"][1],
            json!({"type": "resource_link", "uri": "file:///home/u/.cache/brindle/attachments/20261128-ab12/1", "name": "t1"})
        );
    }

    #[test]
    fn a_windows_hosts_parts_have_windows_uris() {
        let store = Store {
            root: "C:\\c".into(),
            name: "s".into(),
            home: Some("C:\\Users\\u".into()),
            windows: true,
            ..store()
        };
        let texts = BTreeMap::from([(AttachmentId(1), "ok".to_owned())]);
        let (parts, _) = parts("t", &[text(1, "o", 2), link("~\\a.rs")], read(&texts), &store, "C:\\w", EMBEDS);
        assert_eq!(
            parts[1..],
            [
                Part::Embedded {
                    uri: "file:///C:/c/s/1".into(),
                    name: "o".into(),
                    text: "ok".into()
                },
                Part::Link {
                    uri: "file:///C:/Users/u/a.rs".into(),
                    name: "n".into()
                },
            ]
        );
    }
}
