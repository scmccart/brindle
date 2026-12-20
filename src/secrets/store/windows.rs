//! The Windows store (OpenSpec change `env-secrets`, decision 4): values
//! encrypted with AES-256-GCM under a key only a Windows Hello verification
//! yields, and the ciphertext kept in Credential Manager.
//!
//! - **The key:** Brindle's Hello key credential ([`blob::KEY_NAME`]),
//!   opened, or made on first use, signs the fixed [`blob::CHALLENGE`];
//!   `RequestSignAsync` signs with RSASSA-PKCS1-v1_5 and SHA-256, which
//!   Microsoft documents ("Windows Hello", Implementing Windows Hello) and
//!   which is deterministic, so the same key signs it to the same bytes,
//!   and the AES key is their SHA-256 (CNG's `BCryptHash`). The derived
//!   key is kept in wiped memory until [`OsStore::forget`].
//! - **Prompts:** an unlock signs once, so it is one Hello prompt. The
//!   first, which also makes the key, may show two: `RequestCreateAsync`
//!   verifies the person, and so does the sign. The API has no way to
//!   make a key and sign in one verification. Only [`OsStore::unlock`]
//!   asks Hello (OpenSpec change `secrets-unlock-on-request`); it keeps
//!   each prompting operation, and once its [`Cancel`] fires (a workstation
//!   lock) it calls the operation's `Cancel` and answers dismissed. Every
//!   other call works without the key or answers [`StoreError::Locked`]:
//!   `is_open`, `has_secrets` and `list` need none, and reading, writing
//!   and deleting need the key an unlock derived, so a new process (`brindle
//!   secret`) never has it.
//! - **Values:** `BCryptEncrypt` with AES-GCM and a fresh 12-byte nonce per
//!   write, its tag also covering the target and the blob's version
//!   ([`blob::associated_data`]), laid out by [`blob`], written with
//!   `CredWriteW` under `brindle-secret:<name>`, generic and
//!   `CRED_PERSIST_LOCAL_MACHINE`.
//! - **Key loss:** a blob that fails to authenticate is
//!   [`StoreError::Undecryptable`], never a panic (`railway R5`); one of a
//!   newer blob version says so ([`blob::read_problem`]).
//!
//! What this module decides is in [`blob`], tested on every platform.

use parking_lot::Mutex;
use windows::Security::Credentials::{
    KeyCredential, KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialStatus,
};
use windows::Storage::Streams::{DataReader, DataWriter, IBuffer};
use windows::Win32::Foundation::{ERROR_NOT_FOUND, FILETIME, NTSTATUS, STATUS_AUTH_TAG_MISMATCH};
use windows::Win32::Security::Credentials::{
    CRED_FLAGS, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredEnumerateW, CredFree,
    CredReadW, CredWriteW,
};
use windows::Win32::Security::Cryptography::{
    BCRYPT_AES_GCM_ALG_HANDLE, BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO, BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
    BCRYPT_FLAGS, BCRYPT_KEY_HANDLE, BCRYPT_SHA256_ALG_HANDLE, BCryptDecrypt, BCryptDestroyKey, BCryptEncrypt,
    BCryptGenerateSymmetricKey, BCryptHash,
};
use windows::core::{HSTRING, PWSTR};
use zeroize::Zeroizing;

use std::future::IntoFuture;

use futures::future::Either;

use super::blob::{self, Sealed};
use super::key_slot::KeySlot;
use super::{Cancel, StoreError};
use crate::secrets::lock::Unavailable;
use crate::secrets::names::{SecretName, SecretValue};

/// The AES-256 key an unlock derives.
type Key = Zeroizing<[u8; 32]>;

pub struct OsStore {
    /// The key an unlock derived, which a workstation lock's forget wins
    /// against an unlock under way ([`KeySlot`]).
    slot: Mutex<KeySlot<Key>>,
}

impl OsStore {
    pub fn new() -> Self {
        Self { slot: Mutex::new(KeySlot::empty()) }
    }

    pub fn available(&self) -> Result<(), Unavailable> {
        match KeyCredentialManager::IsSupportedAsync().and_then(|op| op.get()) {
            Ok(true) => Ok(()),
            Ok(false) => Err(Unavailable::NoWindowsHello),
            Err(error) => Err(Unavailable::StoreFailed(format!("checking for Windows Hello: {error}"))),
        }
    }

    /// Opens Brindle's Hello key, or makes it, and derives the AES key from
    /// its signature of the challenge: Hello asks for the PIN or a
    /// biometric. Returns at once while a key is kept. Once `cancel` fires,
    /// the Hello operation under way is cancelled and the answer is
    /// [`StoreError::Dismissed`]; a cancel that fired before an operation
    /// starts keeps it from starting, so no Hello dialog shows after a
    /// workstation lock. The key's lock isn't held meanwhile, so the calls
    /// that need no key go on while Hello shows; the app asks for one
    /// unlock at a time. The key is kept only if no workstation lock's
    /// forget came while Hello showed and the cancel hasn't fired
    /// ([`KeySlot::finish`]).
    pub fn unlock(&self, mut cancel: Cancel) -> Result<(), StoreError> {
        let Some(ticket) = self.slot.lock().begin() else { return Ok(()) };
        if cancel.has_fired() {
            return Err(StoreError::Dismissed);
        }
        self.available().map_err(StoreError::Unavailable)?;
        let key = futures::executor::block_on(async {
            let credential = open_or_make(&mut cancel).await?;
            let signature = sign(&credential, &mut cancel).await?;
            sha256(&signature)
        })?;
        let mut slot = self.slot.lock();
        let cancelled = cancel.has_fired();
        slot.finish(ticket, key, cancelled)
    }

    /// The key an unlock derived.
    fn key(&self) -> Result<Key, StoreError> {
        self.slot.lock().key().cloned().ok_or(StoreError::Locked)
    }

    /// Whether an unlock's key is held.
    pub fn is_open(&self) -> Result<bool, StoreError> {
        Ok(self.slot.lock().is_held())
    }

    /// Whether Credential Manager holds a target under Brindle's prefix:
    /// no Hello.
    pub fn has_secrets(&self) -> Result<bool, StoreError> {
        Ok(!self.list()?.is_empty())
    }

    /// Lists the targets under Brindle's prefix. Reads no value, and needs
    /// no unlock.
    pub fn list(&self) -> Result<Vec<SecretName>, StoreError> {
        let filter = HSTRING::from(format!("{}*", blob::TARGET_PREFIX));
        let mut count = 0u32;
        let mut found: *mut *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: the out pointers are valid; what is returned is freed below.
        let listed = unsafe { CredEnumerateW(&filter, None, &mut count, &mut found) };
        match listed {
            Ok(()) => {}
            Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(Vec::new()),
            Err(error) => return Err(StoreError::Failed(format!("listing Credential Manager: {error}"))),
        }
        let mut names = Vec::new();
        for ix in 0..count as usize {
            // SAFETY: CredEnumerateW returned `count` valid credential pointers.
            let target = unsafe { (**found.add(ix)).TargetName.to_string() };
            if let Some(name) = target.ok().as_deref().and_then(blob::name_of) {
                names.push(name);
            }
        }
        // SAFETY: the buffer CredEnumerateW allocated, freed once.
        unsafe { CredFree(found as *const _) };
        names.sort();
        names.dedup();
        Ok(names)
    }

    /// The value of `name`, while an unlock's key is held: else
    /// [`StoreError::Locked`], never Hello.
    pub fn get_quietly(&self, name: &SecretName) -> Result<Option<SecretValue>, StoreError> {
        let key = self.key()?;
        let target = HSTRING::from(blob::target(name));
        let mut read: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: the out pointer is valid; what is returned is freed below.
        match unsafe { CredReadW(&target, CRED_TYPE_GENERIC, None, &mut read) } {
            Ok(()) => {}
            Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(None),
            Err(error) => return Err(StoreError::Failed(format!("reading Credential Manager: {error}"))),
        }
        // SAFETY: CredReadW gave a valid credential whose blob is that long;
        // an empty one (another tool's credential with no password) may
        // have a null blob, which is never made into a slice.
        let bytes = unsafe {
            let credential = &*read;
            if credential.CredentialBlob.is_null() || credential.CredentialBlobSize == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(credential.CredentialBlob, credential.CredentialBlobSize as usize).to_vec()
            }
        };
        // SAFETY: the buffer CredReadW allocated, freed once.
        unsafe { CredFree(read as *const _) };
        let sealed = blob::decode(&bytes).map_err(blob::read_problem)?;
        let plain = open_sealed(&key, &sealed, &blob::associated_data(name))?;
        let text = String::from_utf8(plain.to_vec()).map_err(|_| StoreError::Undecryptable)?;
        Ok(Some(SecretValue::new(text)))
    }

    /// Writes `name`, while an unlock's key is held: else
    /// [`StoreError::Locked`], never Hello.
    pub fn set(&self, name: &SecretName, value: &SecretValue) -> Result<(), StoreError> {
        if value.expose().len() > blob::MAX_VALUE {
            return Err(StoreError::Failed(format!("a value is at most {} bytes on Windows", blob::MAX_VALUE)));
        }
        let key = self.key()?;
        let mut nonce = [0u8; blob::NONCE];
        getrandom::fill(&mut nonce).map_err(|error| StoreError::Failed(format!("making a nonce: {error}")))?;
        let sealed = seal(&key, nonce, value.expose().as_bytes(), &blob::associated_data(name))?;
        let mut bytes = blob::encode(&sealed);
        let mut target: Vec<u16> = blob::target(name).encode_utf16().chain([0]).collect();
        let credential = CREDENTIALW {
            Flags: CRED_FLAGS(0),
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_mut_ptr()),
            Comment: PWSTR::null(),
            LastWritten: FILETIME::default(),
            CredentialBlobSize: bytes.len() as u32,
            CredentialBlob: bytes.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: PWSTR::null(),
            UserName: PWSTR::null(),
        };
        // SAFETY: every pointer in `credential` lives until the call returns.
        unsafe { CredWriteW(&credential, 0) }.map_err(|error| StoreError::Failed(format!("writing Credential Manager: {error}")))
    }

    /// Deletes `name`, while an unlock's key is held (Credential Manager
    /// needs none, but a locked store removes nothing): else
    /// [`StoreError::Locked`], never Hello.
    pub fn delete(&self, name: &SecretName) -> Result<(), StoreError> {
        self.key()?;
        let target = HSTRING::from(blob::target(name));
        // SAFETY: a valid target name.
        match unsafe { CredDeleteW(&target, CRED_TYPE_GENERIC, None) } {
            Ok(()) => Ok(()),
            Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => Ok(()),
            Err(error) => Err(StoreError::Failed(format!("deleting from Credential Manager: {error}"))),
        }
    }

    /// The workstation locked: the derived key is wiped, and an unlock
    /// under way keeps none.
    pub fn forget(&self) {
        self.slot.lock().forget();
    }
}

/// [`StoreError::Dismissed`] once `cancel` has fired: asked right before
/// each Hello operation starts.
fn unless_fired(cancel: &mut Cancel) -> Result<(), StoreError> {
    if cancel.has_fired() { Err(StoreError::Dismissed) } else { Ok(()) }
}

/// Waits for the Hello operation `op` unless `cancel` fires first: then
/// `cancel_op` cancels it, which closes its dialog where Windows does, and
/// the answer is [`StoreError::Dismissed`]. `op` is the operation itself,
/// kept until it answers or is cancelled.
async fn until_cancelled<T>(
    op: impl IntoFuture<Output = windows::core::Result<T>, IntoFuture: Unpin>,
    cancel_op: impl FnOnce() -> windows::core::Result<()>,
    cancel: &mut Cancel,
) -> Result<windows::core::Result<T>, StoreError> {
    let fired = std::pin::pin!(cancel.fired());
    match futures::future::select(op.into_future(), fired).await {
        Either::Left((answer, _)) => Ok(answer),
        Either::Right(((), _)) => {
            if let Err(error) = cancel_op() {
                log::debug!("cancelling the Windows Hello operation: {error}");
            }
            Err(StoreError::Dismissed)
        }
    }
}

/// Brindle's Hello key, opened, or made when there is none; the making,
/// which verifies the person, doesn't start once `cancel` has fired, and is
/// cancelled when it fires meanwhile.
async fn open_or_make(cancel: &mut Cancel) -> Result<KeyCredential, StoreError> {
    let name = HSTRING::from(blob::KEY_NAME);
    let failed = |what: &str, error: windows::core::Error| StoreError::Failed(format!("{what} the Windows Hello key: {error}"));
    let opened = KeyCredentialManager::OpenAsync(&name).and_then(|op| op.get()).map_err(|e| failed("opening", e))?;
    let status = opened.Status().map_err(|e| failed("opening", e))?;
    if status == KeyCredentialStatus::Success {
        return opened.Credential().map_err(|e| failed("opening", e));
    }
    if status != KeyCredentialStatus::NotFound {
        return Err(status_error(status));
    }
    unless_fired(cancel)?;
    let making = KeyCredentialManager::RequestCreateAsync(&name, KeyCredentialCreationOption::FailIfExists)
        .map_err(|e| failed("making", e))?;
    let kept = making.clone();
    let made = until_cancelled(making, move || kept.Cancel(), cancel).await?.map_err(|e| failed("making", e))?;
    match made.Status().map_err(|e| failed("making", e))? {
        KeyCredentialStatus::Success => made.Credential().map_err(|e| failed("making", e)),
        other => Err(status_error(other)),
    }
}

/// `status`, which isn't success, in Brindle's terms. Cancelling the Hello
/// dialog, or choosing another sign-in option there (`UserPrefersPassword`),
/// is a dismissal: Hello is set up, the person declined it this time. Only
/// `IsSupportedAsync` answering false is no Hello ([`OsStore::available`]).
fn status_error(status: KeyCredentialStatus) -> StoreError {
    if status == KeyCredentialStatus::UserCanceled || status == KeyCredentialStatus::UserPrefersPassword {
        StoreError::Dismissed
    } else if status == KeyCredentialStatus::SecurityDeviceLocked {
        StoreError::Failed("the security device is locked".into())
    } else {
        StoreError::Failed(format!("Windows Hello answered {}", status.0))
    }
}

/// The key's signature of the challenge: Hello asks for the PIN or a
/// biometric. It doesn't start once `cancel` has fired (on first use,
/// between the making's prompt and this one), and is cancelled when it
/// fires meanwhile.
async fn sign(credential: &KeyCredential, cancel: &mut Cancel) -> Result<Zeroizing<Vec<u8>>, StoreError> {
    let failed = |error: windows::core::Error| StoreError::Failed(format!("signing with the Windows Hello key: {error}"));
    let challenge = buffer(blob::CHALLENGE).map_err(failed)?;
    unless_fired(cancel)?;
    let signing = credential.RequestSignAsync(&challenge).map_err(failed)?;
    let kept = signing.clone();
    let signed = until_cancelled(signing, move || kept.Cancel(), cancel).await?.map_err(failed)?;
    match signed.Status().map_err(failed)? {
        KeyCredentialStatus::Success => bytes_of(&signed.Result().map_err(failed)?).map_err(failed),
        other => Err(status_error(other)),
    }
}

fn buffer(bytes: &[u8]) -> windows::core::Result<IBuffer> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(bytes)?;
    writer.DetachBuffer()
}

fn bytes_of(buffer: &IBuffer) -> windows::core::Result<Zeroizing<Vec<u8>>> {
    let reader = DataReader::FromBuffer(buffer)?;
    let mut bytes = Zeroizing::new(vec![0u8; buffer.Length()? as usize]);
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

/// SHA-256 of `bytes`, through CNG.
fn sha256(bytes: &[u8]) -> Result<Key, StoreError> {
    let mut digest = Zeroizing::new([0u8; 32]);
    // SAFETY: valid slices; the pseudo-handle needs no opening.
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut *digest) };
    ok(status, "hashing the signature")?;
    Ok(digest)
}

fn ok(status: NTSTATUS, what: &str) -> Result<(), StoreError> {
    if status.is_ok() { Ok(()) } else { Err(StoreError::Failed(format!("{what}: NTSTATUS {:#010x}", status.0))) }
}

/// An AES-GCM key handle, destroyed when it goes.
struct AesKey(BCRYPT_KEY_HANDLE);

impl AesKey {
    fn new(key: &[u8; 32]) -> Result<Self, StoreError> {
        let mut handle = BCRYPT_KEY_HANDLE::default();
        // SAFETY: valid out pointer and key bytes; CNG keeps its own copy.
        let status = unsafe { BCryptGenerateSymmetricKey(BCRYPT_AES_GCM_ALG_HANDLE, &mut handle, None, key, 0) };
        ok(status, "making the AES key")?;
        Ok(Self(handle))
    }
}

impl Drop for AesKey {
    fn drop(&mut self) {
        // SAFETY: a handle BCryptGenerateSymmetricKey made, destroyed once.
        unsafe {
            let _ = BCryptDestroyKey(self.0);
        }
    }
}

/// The cipher mode's parameters over `nonce`, `tag` and the associated
/// data `aad`, which the tag covers.
fn mode_info(
    nonce: &mut [u8; blob::NONCE],
    tag: &mut [u8; blob::TAG],
    aad: &mut [u8],
) -> BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
    BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        cbSize: std::mem::size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
        dwInfoVersion: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
        pbNonce: nonce.as_mut_ptr(),
        cbNonce: blob::NONCE as u32,
        pbAuthData: aad.as_mut_ptr(),
        cbAuthData: aad.len() as u32,
        pbTag: tag.as_mut_ptr(),
        cbTag: blob::TAG as u32,
        ..Default::default()
    }
}

/// `plain` encrypted under `key` with `nonce`, its tag covering `aad`.
fn seal(key: &[u8; 32], mut nonce: [u8; blob::NONCE], plain: &[u8], aad: &[u8]) -> Result<Sealed, StoreError> {
    let handle = AesKey::new(key)?;
    let mut tag = [0u8; blob::TAG];
    let mut aad = aad.to_vec();
    let info = mode_info(&mut nonce, &mut tag, &mut aad);
    let mut ciphertext = vec![0u8; plain.len()];
    let mut written = 0u32;
    // SAFETY: `info` points at `nonce` and `tag`, which outlive the call;
    // GCM's output is as long as its input.
    let status = unsafe {
        BCryptEncrypt(
            handle.0,
            Some(plain),
            Some(&info as *const _ as *const core::ffi::c_void),
            None,
            Some(&mut ciphertext),
            &mut written,
            BCRYPT_FLAGS(0),
        )
    };
    ok(status, "encrypting the value")?;
    ciphertext.truncate(written as usize);
    Ok(Sealed { nonce, ciphertext, tag })
}

/// `sealed` decrypted under `key`: [`StoreError::Undecryptable`] when it
/// fails to authenticate, with `aad` too.
fn open_sealed(key: &[u8; 32], sealed: &Sealed, aad: &[u8]) -> Result<Zeroizing<Vec<u8>>, StoreError> {
    let handle = AesKey::new(key)?;
    let (mut nonce, mut tag) = (sealed.nonce, sealed.tag);
    let mut aad = aad.to_vec();
    let info = mode_info(&mut nonce, &mut tag, &mut aad);
    let mut plain = Zeroizing::new(vec![0u8; sealed.ciphertext.len()]);
    let mut written = 0u32;
    // SAFETY: as in `seal`.
    let status = unsafe {
        BCryptDecrypt(
            handle.0,
            Some(&sealed.ciphertext),
            Some(&info as *const _ as *const core::ffi::c_void),
            None,
            Some(&mut plain),
            &mut written,
            BCRYPT_FLAGS(0),
        )
    };
    if status == STATUS_AUTH_TAG_MISMATCH {
        return Err(StoreError::Undecryptable);
    }
    ok(status, "decrypting the value")?;
    plain.truncate(written as usize);
    Ok(plain)
}


#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [0x42; 32];

    #[test]
    fn a_value_sealed_under_a_key_opens_under_it_and_not_under_another() {
        let a = blob::associated_data(&SecretName::parse("a").unwrap());
        let b = blob::associated_data(&SecretName::parse("b").unwrap());
        let sealed = seal(&KEY, [1; blob::NONCE], b"sk-123", &a).expect("seal");
        assert_ne!(sealed.ciphertext, b"sk-123");
        let stored = blob::encode(&sealed);
        assert!(!stored.windows(6).any(|w| w == b"sk-123"));
        let read = blob::decode(&stored).expect("decode");
        assert_eq!(&*open_sealed(&KEY, &read, &a).expect("open"), b"sk-123");
        assert_eq!(open_sealed(&[0x43; 32], &read, &a), Err(StoreError::Undecryptable));
        // N1: a blob copied under another name doesn't open.
        assert_eq!(open_sealed(&KEY, &read, &b), Err(StoreError::Undecryptable));
    }

    #[test]
    fn sha256_of_the_signature_is_the_key() {
        let digest = sha256(b"abc").expect("hash");
        assert_eq!(digest[..4], [0xba, 0x78, 0x16, 0xbf]);
    }
}
