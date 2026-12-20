//! What the Windows store decides, ungated so it is tested on every
//! platform (`fcis R7`, `ports R7`; OpenSpec change `env-secrets`,
//! decision 4): a value's stored blob, `version(1) | nonce(12) |
//! ciphertext | tag(16)`, the Credential Manager target a secret is kept
//! under, `brindle-secret:<name>`, and the fixed challenge Hello signs.
//!
//! Pure: the seam encrypts and decrypts; this lays out and reads back the
//! bytes.

use crate::secrets::names::SecretName;

/// The blob layout's version.
pub const VERSION: u8 = 1;
/// AES-GCM's nonce, in bytes.
pub const NONCE: usize = 12;
/// AES-GCM's tag, in bytes.
pub const TAG: usize = 16;
/// The most a blob may hold: Credential Manager keeps at most 2560 bytes
/// of a generic credential's blob (`CRED_MAX_CREDENTIAL_BLOB_SIZE`).
pub const MAX_BLOB: usize = 5 * 512;
/// The longest value a blob holds.
pub const MAX_VALUE: usize = MAX_BLOB - 1 - NONCE - TAG;

/// What Hello signs to give the key: the same bytes every time, so the
/// same key signs them to the same signature (PKCS#1 v1.5 is
/// deterministic).
pub const CHALLENGE: &[u8] = b"brindle-secrets/v1";

/// The name of Brindle's Hello key credential.
pub const KEY_NAME: &str = "Brindle secrets";

/// The prefix of every target Brindle writes.
pub const TARGET_PREFIX: &str = "brindle-secret:";

/// The Credential Manager target `name` is kept under.
pub fn target(name: &SecretName) -> String {
    format!("{TARGET_PREFIX}{name}")
}

/// The data a blob's AES-GCM tag also covers: its target and the layout's
/// version, so a blob copied from one name to another, or read as another
/// version, fails to authenticate.
pub fn associated_data(name: &SecretName) -> Vec<u8> {
    let mut data = target(name).into_bytes();
    data.push(VERSION);
    data
}

/// What a stored blob that isn't one means to a read: one from a newer
/// Brindle is a failure that says so, so it isn't re-set (and lost) by
/// this one; any other is undecryptable (re-set it).
pub fn read_problem(problem: BlobProblem) -> super::StoreError {
    match problem {
        BlobProblem::Version(version) => {
            super::StoreError::Failed(format!("the stored value was written by a newer Brindle (blob version {version})"))
        }
        BlobProblem::TooShort | BlobProblem::TooLong => super::StoreError::Undecryptable,
    }
}

/// The secret a target names, or `None` for one that isn't Brindle's or
/// whose name isn't valid.
pub fn name_of(target: &str) -> Option<SecretName> {
    SecretName::parse(target.strip_prefix(TARGET_PREFIX)?).ok()
}

/// The stored parts of one value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sealed {
    pub nonce: [u8; NONCE],
    pub ciphertext: Vec<u8>,
    pub tag: [u8; TAG],
}

/// Why stored bytes aren't a blob.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlobProblem {
    TooShort,
    TooLong,
    /// A version this build doesn't read.
    Version(u8),
}

/// `sealed` laid out as it is stored.
pub fn encode(sealed: &Sealed) -> Vec<u8> {
    let mut blob = Vec::with_capacity(1 + NONCE + sealed.ciphertext.len() + TAG);
    blob.push(VERSION);
    blob.extend_from_slice(&sealed.nonce);
    blob.extend_from_slice(&sealed.ciphertext);
    blob.extend_from_slice(&sealed.tag);
    blob
}

/// The parts `blob` holds, never panicking on what the store gave
/// (`railway R5`).
pub fn decode(blob: &[u8]) -> Result<Sealed, BlobProblem> {
    if blob.len() > MAX_BLOB {
        return Err(BlobProblem::TooLong);
    }
    let (&version, rest) = blob.split_first().ok_or(BlobProblem::TooShort)?;
    if version != VERSION {
        return Err(BlobProblem::Version(version));
    }
    if rest.len() < NONCE + TAG {
        return Err(BlobProblem::TooShort);
    }
    let (nonce, rest) = rest.split_at(NONCE);
    let (ciphertext, tag) = rest.split_at(rest.len() - TAG);
    let mut sealed = Sealed { nonce: [0; NONCE], ciphertext: ciphertext.to_vec(), tag: [0; TAG] };
    sealed.nonce.copy_from_slice(nonce);
    sealed.tag.copy_from_slice(tag);
    Ok(sealed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sealed(ciphertext: &[u8]) -> Sealed {
        Sealed { nonce: [7; NONCE], ciphertext: ciphertext.to_vec(), tag: [9; TAG] }
    }

    #[test]
    fn a_blob_is_the_version_the_nonce_the_ciphertext_and_the_tag() {
        let blob = encode(&sealed(b"abc"));
        assert_eq!(blob.len(), 1 + 12 + 3 + 16);
        assert_eq!(blob[0], 1);
        assert_eq!(&blob[1..13], &[7; 12]);
        assert_eq!(&blob[13..16], b"abc");
        assert_eq!(&blob[16..], &[9; 16]);
        assert_eq!(decode(&blob), Ok(sealed(b"abc")));
    }

    #[test]
    fn an_empty_value_round_trips() {
        assert_eq!(decode(&encode(&sealed(b""))), Ok(sealed(b"")));
    }

    #[test]
    fn bytes_that_are_no_blob_are_refused_without_a_panic() {
        assert_eq!(decode(&[]), Err(BlobProblem::TooShort));
        assert_eq!(decode(&[1; 28]), Err(BlobProblem::TooShort));
        assert_eq!(decode(&[2; 40]), Err(BlobProblem::Version(2)));
        assert_eq!(decode(&vec![1; MAX_BLOB + 1]), Err(BlobProblem::TooLong));
        for len in 0..64 {
            let _ = decode(&vec![1; len]);
        }
    }

    #[test]
    fn a_secret_is_kept_under_its_prefixed_target() {
        let name = SecretName::parse("openai").unwrap();
        assert_eq!(target(&name), "brindle-secret:openai");
        assert_eq!(name_of("brindle-secret:openai"), Some(name));
        assert_eq!(name_of("other:openai"), None);
        assert_eq!(name_of("brindle-secret:bad name"), None);
        assert_eq!(MAX_VALUE, 2560 - 29);
    }

    /// N1: the tag covers the target and the version, so names' blobs
    /// differ in what they authenticate.
    #[test]
    fn the_associated_data_names_the_target_and_the_version() {
        let a = associated_data(&SecretName::parse("a").unwrap());
        assert_eq!(a, b"brindle-secret:a\x01");
        assert_ne!(a, associated_data(&SecretName::parse("b").unwrap()));
    }

    /// N2: a blob from a newer Brindle says so, rather than "re-set it".
    #[test]
    fn a_blob_from_a_newer_brindle_is_no_re_set() {
        let newer = read_problem(BlobProblem::Version(2));
        assert!(matches!(&newer, super::super::StoreError::Failed(why) if why.contains("newer Brindle")), "{newer:?}");
        assert_eq!(read_problem(BlobProblem::TooShort), super::super::StoreError::Undecryptable);
    }
}
