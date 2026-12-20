//! The Linux store: the freedesktop Secret Service through `oo7`'s D-Bus
//! client, whichever provider owns the bus name (OpenSpec changes
//! `env-secrets`, decision 3, and `secrets-unlock-on-request`). Never
//! `Keyring::new()`, whose sandbox path falls back to a file keyring.
//!
//! Each secret is an item of the default collection, labelled `Brindle
//! secret <name>`, with the attributes `application=brindle` and
//! `brindle-secret=<name>`. `oo7` is async: each call blocks on it here.
//!
//! Only [`OsStore::unlock`] may show a prompt. Every other call stays off
//! the Secret Service's prompting methods:
//! - none goes through `Keyring::host()`, whose `default_collection` makes
//!   a collection when there is no default one, which prompts for its
//!   password; the default collection is looked up by its alias alone;
//! - every call reads the default collection's `Locked` property first,
//!   which never prompts, and never searches a locked collection (review
//!   S5): a provider may answer `SearchItems` with its own unlock dialog
//!   (KeePassXC's "unlock before search"). `list` answers
//!   [`StoreError::Locked`] for a locked one, and the store's saved flag
//!   says whether it holds a Brindle secret ([`super::held_flag`]);
//! - `get_quietly`, `set` and `delete` answer [`StoreError::Locked`]
//!   rather than call `SearchItems`, `GetSecret`, `CreateItem` or `Delete`
//!   on a locked collection (or on none);
//! - `set` and `delete` call `CreateItem` and `Delete` themselves rather
//!   than through `oo7`, which follows a prompt the provider answers with:
//!   the provider may lock the collection between the check and the call,
//!   or ask to confirm a deletion. Such a prompt is dismissed unshown and
//!   the write answers [`StoreError::Locked`], so neither `brindle secret`
//!   nor a request handed to the instance ever shows one.
//!
//! The unlock calls the service's `Unlock` (or `CreateCollection`, when
//! there is no default collection) itself rather than through `oo7`, which
//! keeps the prompt to itself: that way a workstation lock can `Dismiss`
//! the prompt object and close its dialog.
//!
//! Only the unlock starts a provider. A call sent to
//! `org.freedesktop.secrets` while nobody owns the name has the bus start
//! the provider it can activate (KWallet's `ksecretd`, say), which may open
//! its wallet with a prompt of its own, with nobody there. So every other
//! call first asks the bus for the name's owner (`GetNameOwner`, which
//! starts nothing), and while there is none it calls nothing: a provider
//! the bus could start but nobody has counts as a locked store, which the
//! saved flag speaks for, and each later call asks the bus again. The
//! writes' own calls go to that owner's unique name, which the bus never
//! starts anything for. The unlock, the person's own ask, starts it with
//! `StartServiceByName`.

use std::collections::HashMap;
use std::sync::Arc;

use futures::StreamExt as _;
use futures::future::Either;
use oo7::dbus::api;
use oo7::zbus;
use oo7::zbus::{OwnedObjectPath, OwnedVariant, Variant};
use parking_lot::Mutex;

use super::{Cancel, StoreError};
use crate::secrets::lock::Unavailable;
use crate::secrets::names::{SecretName, SecretValue};

/// The attribute every item of Brindle's carries.
const APPLICATION: (&str, &str) = ("application", "brindle");
/// The attribute naming the secret.
const NAME: &str = "brindle-secret";
/// The Secret Service's bus name.
const SERVICE: &str = "org.freedesktop.secrets";
/// Its object and interfaces.
const SERVICE_PATH: &str = "/org/freedesktop/secrets";
const SERVICE_INTERFACE: &str = "org.freedesktop.Secret.Service";
const COLLECTION_INTERFACE: &str = "org.freedesktop.Secret.Collection";
const ITEM_INTERFACE: &str = "org.freedesktop.Secret.Item";
const PROMPT_INTERFACE: &str = "org.freedesktop.Secret.Prompt";
/// The default collection's alias.
const DEFAULT: &str = "default";
/// How long a method call may take before it fails; a prompt's answer is a
/// signal, which this doesn't bound.
const CALL_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// The Secret Service as reached: the bus connection, the provider that
/// owned the name then, `oo7`'s session on it, and Brindle's own session
/// for writes.
struct Reached {
    connection: zbus::Connection,
    /// The provider's unique name: a new owner (the provider restarted) is
    /// reached afresh, since the sessions were the old one's.
    owner: zbus::names::OwnedUniqueName,
    service: oo7::dbus::Service,
    writer: Writer,
}

/// A session of Brindle's own on the service, which a write's `CreateItem`
/// sends its value in: encrypted, as `oo7` does, unless the provider offers
/// only plain sessions.
struct Writer {
    session: Arc<api::Session>,
    /// The session's AES key; `None` for a plain session.
    key: Option<oo7::Key>,
}

impl Writer {
    /// Opens the session: encrypted, or plain when the provider refuses an
    /// encrypted one (as `oo7`'s own `Service::new_with_connection`).
    async fn open(connection: &zbus::Connection) -> Result<Self, StoreError> {
        let crypto = |error: oo7::crypto::Error| StoreError::Failed(format!("making the Secret Service session's key: {error}"));
        let service = api::Service::new(connection).await.map_err(dbus_error)?;
        let private = oo7::Key::generate_private_key().map_err(crypto)?;
        let public = oo7::Key::generate_public_key(&private).map_err(crypto)?;
        match service.open_session(Some(public)).await {
            Ok((Some(theirs), session)) => {
                let key = oo7::Key::generate_aes_key(&private, &theirs).map_err(crypto)?;
                Ok(Self { session: Arc::new(session), key: Some(key) })
            }
            Ok((None, _)) => Err(StoreError::Failed("the Secret Service gave no key for an encrypted session".into())),
            Err(error) if refused_encryption(&error) => {
                let (_, session) = service.open_session(None).await.map_err(dbus_error)?;
                Ok(Self { session: Arc::new(session), key: None })
            }
            Err(error) => Err(dbus_error(error)),
        }
    }

    /// `value` as this session sends it.
    fn secret(&self, value: &SecretValue) -> Result<api::DBusSecret, StoreError> {
        match &self.key {
            Some(key) => api::DBusSecret::new_encrypted(self.session.clone(), value.expose(), key).map_err(dbus_error),
            None => Ok(api::DBusSecret::new(self.session.clone(), value.expose())),
        }
    }
}

/// Whether `error`, opening an encrypted session, is the provider refusing
/// the algorithm (a method error), so a plain session is tried.
fn refused_encryption(error: &oo7::dbus::Error) -> bool {
    use oo7::dbus::{Error as DBus, ServiceError};
    matches!(
        error,
        DBus::ZBus(zbus::Error::MethodError(..) | zbus::Error::FDO(_))
            | DBus::Service(ServiceError::ZBus(zbus::Error::MethodError(..) | zbus::Error::FDO(_)))
    )
}

/// The Secret Service, reached once and kept.
pub struct OsStore {
    reached: Mutex<Option<Arc<Reached>>>,
    /// A private bus's address in place of the session bus: the
    /// real-process test's.
    #[cfg(test)]
    address: Option<String>,
}

impl OsStore {
    pub fn new() -> Self {
        Self {
            reached: Mutex::new(None),
            #[cfg(test)]
            address: None,
        }
    }

    /// The store on the bus at `address`.
    #[cfg(test)]
    fn on_bus(address: &str) -> Self {
        Self { reached: Mutex::new(None), address: Some(address.to_string()) }
    }

    /// Runs `call` on the provider that owns the Secret Service's name now,
    /// and `None` without calling anything while nobody does: never starts
    /// one (see the module's notes). Every call but the unlock goes this
    /// way.
    fn quietly<T>(&self, call: impl AsyncFnOnce(&Reached) -> Result<T, StoreError>) -> Result<Option<T>, StoreError> {
        self.run(async || {
            let connection = self.connection().await?;
            let Some(owner) = owner(&connection).await? else { return Ok(None) };
            let reached = self.reached_on(connection, owner).await?;
            call(&reached).await.map(Some)
        })
    }

    /// Runs `call` on the Secret Service, starting its provider first when
    /// nobody owns the name and the bus can start one. Only the unlock, the
    /// person's own ask, goes this way.
    fn starting<T>(&self, call: impl AsyncFnOnce(&Reached) -> Result<T, StoreError>) -> Result<T, StoreError> {
        self.run(async || {
            let connection = self.connection().await?;
            let owner = match owner(&connection).await? {
                Some(owner) => owner,
                None => {
                    start(&connection).await?;
                    owner(&connection).await?.ok_or(StoreError::Unavailable(Unavailable::NoSecretService))?
                }
            };
            let reached = self.reached_on(connection, owner).await?;
            call(&reached).await
        })
    }

    /// Runs `body`, after which a service that went away is reached afresh
    /// next time. The lock is held only while reaching, so a prompt that
    /// shows doesn't hold back the calls that never prompt.
    fn run<T>(&self, body: impl AsyncFnOnce() -> Result<T, StoreError>) -> Result<T, StoreError> {
        futures::executor::block_on(async {
            let done = body().await;
            if let Err(StoreError::Unavailable(_)) = &done {
                *self.reached.lock() = None;
            }
            done
        })
    }

    /// The kept connection, or a new one when none is kept. Connecting asks
    /// the bus alone.
    async fn connection(&self) -> Result<zbus::Connection, StoreError> {
        let kept = self.reached.lock().as_ref().map(|reached| reached.connection.clone());
        match kept {
            Some(connection) => Ok(connection),
            None => self.bus().await.map_err(zbus_error),
        }
    }

    /// The service as reached on `owner`: the kept one if it was reached on
    /// the same owner, else reached afresh and kept.
    async fn reached_on(&self, connection: zbus::Connection, owner: zbus::names::OwnedUniqueName) -> Result<Arc<Reached>, StoreError> {
        let kept = self.reached.lock().clone();
        if let Some(kept) = kept.filter(|kept| kept.owner == owner) {
            return Ok(kept);
        }
        let reached = Arc::new(reach(connection, owner).await?);
        *self.reached.lock() = Some(reached.clone());
        Ok(reached)
    }

    /// The session bus (or the test's private one).
    async fn bus(&self) -> zbus::Result<zbus::Connection> {
        #[cfg(test)]
        if let Some(address) = &self.address {
            return zbus::connection::Builder::address(address.as_str()).method_timeout(CALL_LIMIT).build().await;
        }
        zbus::connection::Builder::session().method_timeout(CALL_LIMIT).build().await
    }

    /// Whether a program owns the Secret Service's name, or the bus can
    /// start one for it. Only asks the bus: it never reaches the keyring,
    /// so it makes no collection and shows no prompt (OpenSpec change
    /// `env-secrets`, S2 of its review), and it starts no provider (only
    /// the unlock does).
    pub fn available(&self) -> Result<(), Unavailable> {
        futures::executor::block_on(async {
            let Ok(connection) = self.bus().await else { return Err(Unavailable::NoSecretService) };
            let asked = |error: zbus::Error| Unavailable::StoreFailed(format!("asking the session bus for the Secret Service: {error}"));
            let bus = zbus::fdo::DBusProxy::new(&connection).await.map_err(asked)?;
            if bus.name_has_owner(service_name().into()).await.map_err(|error| asked(error.into()))? {
                return Ok(());
            }
            let activatable = bus.list_activatable_names().await.map_err(|error| asked(error.into()))?;
            if activatable.iter().any(|name| name.as_str() == SERVICE) { Ok(()) } else { Err(Unavailable::NoSecretService) }
        })
    }

    /// Unlocks the default collection: the provider's prompt, dismissed
    /// once `cancel` fires. With no default collection, makes one, which
    /// prompts for its password; the person asked, so the store can be
    /// written. With no provider running, has the bus start the one it
    /// can, which may open its store with a prompt of its own.
    pub fn unlock(&self, cancel: Cancel) -> Result<(), StoreError> {
        self.starting(async |reached| {
            let prompt = match default_collection(reached).await? {
                Some(collection) => {
                    if !collection.is_locked().await.map_err(dbus_error)? {
                        return Ok(());
                    }
                    let collections = vec![OwnedObjectPath::from(collection.path().to_owned())];
                    let reply = service_call(reached, "Unlock", &(collections,)).await?;
                    let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) = reply.body().deserialize().map_err(zbus_error)?;
                    prompt
                }
                None => {
                    let properties = HashMap::from([("org.freedesktop.Secret.Collection.Label", Variant::from("Default"))]);
                    let reply = service_call(reached, "CreateCollection", &(properties, DEFAULT)).await?;
                    let (_, prompt): (OwnedObjectPath, OwnedObjectPath) = reply.body().deserialize().map_err(zbus_error)?;
                    prompt
                }
            };
            prompted(&reached.connection, prompt, cancel).await
        })
    }

    /// Whether the default collection is there and unlocked (by the
    /// provider at login, or an earlier unlock). Reads its `Locked`
    /// property only; with no provider running, it isn't open.
    pub fn is_open(&self) -> Result<bool, StoreError> {
        let open = self.quietly(async |reached| match default_collection(reached).await? {
            Some(collection) => Ok(!collection.is_locked().await.map_err(dbus_error)?),
            None => Ok(false),
        })?;
        Ok(open.unwrap_or(false))
    }

    /// The names of Brindle's items in the open default collection, which
    /// is the only one Brindle writes. With none there is nothing to
    /// search, and none is held. A locked one is never searched (review
    /// S5): [`StoreError::Locked`], as with no provider running.
    pub fn list(&self) -> Result<Vec<SecretName>, StoreError> {
        let names = self.quietly(async |reached| {
            let Some(collection) = default_collection(reached).await? else { return Ok(Vec::new()) };
            if collection.is_locked().await.map_err(dbus_error)? {
                return Err(StoreError::Locked);
            }
            let mut names = Vec::new();
            for item in collection.search_items(&HashMap::from([APPLICATION])).await.map_err(dbus_error)? {
                let attributes = item.attributes().await.map_err(dbus_error)?;
                if let Some(name) = attributes.get(NAME).and_then(|name| SecretName::parse(name).ok()) {
                    names.push(name);
                }
            }
            Ok(names)
        })?;
        let mut names = names.ok_or(StoreError::Locked)?;
        names.sort();
        names.dedup();
        Ok(names)
    }

    /// The value of `name`, read from the open default collection. With
    /// none, the store isn't open (as [`OsStore::is_open`] says), so
    /// [`StoreError::Locked`]: only the unlock makes one, or starts a
    /// provider that isn't running.
    pub fn get_quietly(&self, name: &SecretName) -> Result<Option<SecretValue>, StoreError> {
        self.quietly(async |reached| {
            let Some(collection) = default_collection(reached).await? else { return Err(StoreError::Locked) };
            if collection.is_locked().await.map_err(dbus_error)? {
                return Err(StoreError::Locked);
            }
            let items = collection.search_items(&attributes(name)).await.map_err(dbus_error)?;
            let Some(item) = items.into_iter().next() else { return Ok(None) };
            Ok(Some(item.secret().await.map_err(dbus_error)?))
        })?
        .ok_or(StoreError::Locked)
        .and_then(|secret| secret.map(|secret| utf8_value(secret.as_bytes())).transpose())
    }

    /// Writes into the open default collection. With none, a locked one,
    /// or no provider running, [`StoreError::Locked`]: making, unlocking or
    /// starting it is the unlock's. A prompt the provider answers
    /// `CreateItem` with is dismissed unshown, and the write is locked
    /// ([`create_item`]).
    pub fn set(&self, name: &SecretName, value: &SecretValue) -> Result<(), StoreError> {
        self.quietly(async |reached| {
            let Some(collection) = default_collection(reached).await? else { return Err(StoreError::Locked) };
            if collection.is_locked().await.map_err(dbus_error)? {
                return Err(StoreError::Locked);
            }
            create_item(reached, collection.path().to_owned().into(), name, value).await
        })?
        .ok_or(StoreError::Locked)
    }

    /// Deletes `name` from the open default collection: [`StoreError::Locked`]
    /// with a locked one or no provider running, and nothing to do with
    /// none. A prompt the provider answers `Delete` with is dismissed
    /// unshown, and the delete is locked ([`delete_item`]).
    pub fn delete(&self, name: &SecretName) -> Result<(), StoreError> {
        self.quietly(async |reached| {
            let Some(collection) = default_collection(reached).await? else { return Ok(()) };
            if collection.is_locked().await.map_err(dbus_error)? {
                return Err(StoreError::Locked);
            }
            for item in collection.search_items(&attributes(name)).await.map_err(dbus_error)? {
                delete_item(reached, item.path().to_owned().into()).await?;
            }
            Ok(())
        })?
        .ok_or(StoreError::Locked)
    }

    /// The provider keeps its own lock: nothing to forget.
    pub fn forget(&self) {}
}

/// Opens the sessions on `connection`, whose Secret Service name `owner`
/// owns. Neither unlocks nor looks up, let alone makes, a collection.
async fn reach(connection: zbus::Connection, owner: zbus::names::OwnedUniqueName) -> Result<Reached, StoreError> {
    let service = oo7::dbus::Service::new_with_connection(&connection).await.map_err(dbus_error)?;
    let writer = Writer::open(&connection).await?;
    Ok(Reached { connection, owner, service, writer })
}

/// The Secret Service's bus name.
fn service_name() -> zbus::names::WellKnownName<'static> {
    zbus::names::WellKnownName::from_static_str_unchecked(SERVICE)
}

/// Who owns the Secret Service's name now, or `None`: asks the bus alone
/// (`GetNameOwner`), which starts nothing.
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "a foreign enum: zbus's errors, of which only the no-owner one is an answer"
)]
async fn owner(connection: &zbus::Connection) -> Result<Option<zbus::names::OwnedUniqueName>, StoreError> {
    let bus = zbus::fdo::DBusProxy::new(connection).await.map_err(zbus_error)?;
    match bus.get_name_owner(service_name().into()).await {
        Ok(owner) => Ok(Some(owner)),
        Err(zbus::fdo::Error::NameHasNoOwner(_)) => Ok(None),
        Err(error) => Err(zbus_error(error.into())),
    }
}

/// Has the bus start the Secret Service's provider (`StartServiceByName`):
/// only for the person's unlock. No provider it can start is no store.
async fn start(connection: &zbus::Connection) -> Result<(), StoreError> {
    let bus = zbus::fdo::DBusProxy::new(connection).await.map_err(zbus_error)?;
    bus.start_service_by_name(service_name(), 0).await.map_err(|error| zbus_error(error.into()))?;
    Ok(())
}

/// The default collection, by its alias; `None` when there is none. Never
/// makes one.
async fn default_collection(reached: &Reached) -> Result<Option<oo7::dbus::Collection>, StoreError> {
    reached.service.with_alias(DEFAULT).await.map_err(dbus_error)
}

/// Calls `method` of the Secret Service with `body`.
async fn service_call<B>(reached: &Reached, method: &str, body: &B) -> Result<zbus::Message, StoreError>
where
    B: serde::Serialize + zbus::DynamicType,
{
    reached
        .connection
        .call_method(Some(SERVICE), SERVICE_PATH, Some(SERVICE_INTERFACE), method, body)
        .await
        .map_err(zbus_error)
}

/// Calls `method` of `interface` on the object at `path` with `body`. Sent
/// to the provider's unique name, which the bus never starts anything for:
/// one that went away since is no store.
async fn object_call<B>(reached: &Reached, path: &OwnedObjectPath, interface: &str, method: &str, body: &B) -> Result<zbus::Message, StoreError>
where
    B: serde::Serialize + zbus::DynamicType,
{
    reached
        .connection
        .call_method(Some(reached.owner.as_str()), path.as_str(), Some(interface), method, body)
        .await
        .map_err(zbus_error)
}

/// `CreateItem` on the collection at `collection`, replacing `name`'s item:
/// [`StoreError::Locked`] when the provider answers with a prompt, which is
/// dismissed unshown ([`refuse_prompt`]).
async fn create_item(reached: &Reached, collection: OwnedObjectPath, name: &SecretName, value: &SecretValue) -> Result<(), StoreError> {
    let properties = api::Properties::for_item(&format!("Brindle secret {name}"), &attributes(name));
    let secret = reached.writer.secret(value)?;
    let reply = object_call(reached, &collection, COLLECTION_INTERFACE, "CreateItem", &(properties, &secret, true)).await?;
    let (_item, prompt): (OwnedObjectPath, OwnedObjectPath) = reply.body().deserialize().map_err(zbus_error)?;
    refuse_prompt(reached, prompt).await
}

/// `Delete` on the item at `item`: [`StoreError::Locked`] when the provider
/// answers with a prompt, which is dismissed unshown ([`refuse_prompt`]).
async fn delete_item(reached: &Reached, item: OwnedObjectPath) -> Result<(), StoreError> {
    let reply = object_call(reached, &item, ITEM_INTERFACE, "Delete", &()).await?;
    let prompt: OwnedObjectPath = reply.body().deserialize().map_err(zbus_error)?;
    refuse_prompt(reached, prompt).await
}

/// A write's prompt (none at `/`): only an unlock may show one, so it is
/// dismissed without its `Prompt` ever being called, and the write counts
/// as locked.
async fn refuse_prompt(reached: &Reached, prompt: OwnedObjectPath) -> Result<(), StoreError> {
    if prompt.as_str() == "/" {
        return Ok(());
    }
    if let Err(error) = object_call(reached, &prompt, PROMPT_INTERFACE, "Dismiss", &()).await {
        log::debug!("dismissing a write's Secret Service prompt: {error}");
    }
    Err(StoreError::Locked)
}

/// What the prompt at `path` answers (none at `/`): shown with its
/// `Prompt`, then its `Completed` signal, or `cancel`, which calls its
/// `Dismiss` to close the dialog and counts as dismissed. A `cancel` that
/// fired before it showed dismisses it without showing it.
async fn prompted(connection: &zbus::Connection, path: OwnedObjectPath, mut cancel: Cancel) -> Result<(), StoreError> {
    if path.as_str() == "/" {
        return Ok(());
    }
    let prompt = zbus::proxy::Builder::<zbus::Proxy>::new(connection)
        .destination(SERVICE)
        .path(path)
        .interface(PROMPT_INTERFACE)
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
        .map_err(zbus_error)?;
    let dismiss = async |prompt: &zbus::Proxy<'_>| {
        if let Err(error) = prompt.call_method("Dismiss", &()).await {
            log::debug!("dismissing the Secret Service's prompt: {error}");
        }
        Err(StoreError::Dismissed)
    };
    if cancel.has_fired() {
        return dismiss(&prompt).await;
    }
    let mut completed = prompt.receive_signal("Completed").await.map_err(zbus_error)?;
    // Asked again: the cancel may have fired while the signal was being
    // subscribed to, and then the dialog never shows.
    if cancel.has_fired() {
        return dismiss(&prompt).await;
    }
    // The window to put the dialog over: none, so the provider places it.
    prompt.call_method("Prompt", &"").await.map_err(zbus_error)?;
    let answer = completed.next();
    let fired = std::pin::pin!(cancel.fired());
    match futures::future::select(answer, fired).await {
        Either::Left((Some(message), _)) => {
            let (dismissed, _result): (bool, OwnedVariant) = message.body().deserialize().map_err(zbus_error)?;
            if dismissed { Err(StoreError::Dismissed) } else { Ok(()) }
        }
        Either::Left((None, _)) => Err(StoreError::Failed("the Secret Service's prompt ended without an answer".into())),
        Either::Right(((), _)) => dismiss(&prompt).await,
    }
}

/// A stored value as text: one that isn't UTF-8 can't go in an environment,
/// and is unreadable rather than silently changed.
fn utf8_value(bytes: &[u8]) -> Result<SecretValue, StoreError> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok(SecretValue::new(text.to_string())),
        Err(_) => Err(StoreError::Failed("the stored value isn't UTF-8 text".into())),
    }
}

/// The attributes of `name`'s item.
fn attributes(name: &SecretName) -> HashMap<&'static str, String> {
    HashMap::from([(APPLICATION.0, APPLICATION.1.to_string()), (NAME, name.to_string())])
}

/// A call's error in Brindle's terms, read as the Secret Service's errors
/// (a locked object is `IsLocked`).
fn zbus_error(error: zbus::Error) -> StoreError {
    dbus_error(oo7::dbus::Error::Service(oo7::dbus::ServiceError::from(error)))
}

fn dbus_error(error: oo7::dbus::Error) -> StoreError {
    store_error(&oo7::Error::DBus(error))
}

/// `error` in Brindle's terms: no owner of the Secret Service's name (or no
/// session bus) is no store, a dismissed prompt is a dismissal, a locked
/// collection is locked, and the rest is a failure in `oo7`'s words.
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "foreign enums: oo7's and zbus's errors, of which only the no-service, dismissed and locked shapes count"
)]
fn store_error(error: &oo7::Error) -> StoreError {
    use oo7::dbus::{Error as DBus, ServiceError};
    let no_service = |error: &zbus::Error| match error {
        zbus::Error::FDO(fdo) => {
            matches!(**fdo, zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_))
        }
        zbus::Error::MethodError(name, _, _) => {
            matches!(name.as_str(), "org.freedesktop.DBus.Error.ServiceUnknown" | "org.freedesktop.DBus.Error.NameHasNoOwner")
        }
        zbus::Error::Address(_) | zbus::Error::InputOutput(_) | zbus::Error::Handshake(_) => true,
        _ => false,
    };
    match error {
        oo7::Error::DBus(DBus::Dismissed) => StoreError::Dismissed,
        oo7::Error::DBus(DBus::Service(ServiceError::IsLocked(_))) => StoreError::Locked,
        oo7::Error::DBus(DBus::ZBus(zbus) | DBus::Service(ServiceError::ZBus(zbus))) if no_service(zbus) => {
            StoreError::Unavailable(Unavailable::NoSecretService)
        }
        other => StoreError::Failed(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::lock::Seen;

    #[test]
    fn no_owner_of_the_secret_service_is_no_store() {
        let unknown = oo7::Error::DBus(oo7::dbus::Error::ZBus(zbus::Error::FDO(Box::new(
            zbus::fdo::Error::ServiceUnknown("org.freedesktop.secrets".into()),
        ))));
        assert_eq!(store_error(&unknown), StoreError::Unavailable(Unavailable::NoSecretService));
        let no_bus = oo7::Error::DBus(oo7::dbus::Error::ZBus(zbus::Error::Address("no session bus".into())));
        assert_eq!(store_error(&no_bus), StoreError::Unavailable(Unavailable::NoSecretService));
        assert_eq!(zbus_error(zbus::Error::Address("no session bus".into())), StoreError::Unavailable(Unavailable::NoSecretService));
    }

    #[test]
    fn a_dismissed_prompt_is_a_dismissal_and_a_locked_collection_is_locked() {
        assert_eq!(store_error(&oo7::Error::DBus(oo7::dbus::Error::Dismissed)), StoreError::Dismissed);
        let locked = oo7::Error::DBus(oo7::dbus::Error::Service(oo7::dbus::ServiceError::IsLocked("x".into())));
        assert_eq!(store_error(&locked), StoreError::Locked);
        let other = store_error(&oo7::Error::DBus(oo7::dbus::Error::Deleted));
        assert!(matches!(other, StoreError::Failed(_)), "{other:?}");
    }

    /// A real Secret Service: `gnome-keyring-daemon` on a private
    /// `dbus-daemon`, when both are installed (skipped otherwise). Its
    /// login collection starts unlocked with the password it is given, so no
    /// prompt shows.
    #[test]
    fn a_secret_set_on_a_real_secret_service_is_listed_read_and_deleted() {
        let Some(bus) = support::Bus::start() else { return };
        let store = OsStore::on_bus(&bus.address);
        let name = SecretName::parse("brindle-test").unwrap();
        // S2: the check asks the bus only; the keyring isn't reached yet.
        assert_eq!(store.available(), Ok(()));
        assert!(store.reached.lock().is_none(), "the check reached the keyring");
        assert_eq!(store.list(), Ok(Vec::new()));
        assert_eq!(store.is_open(), Ok(true), "the login collection starts unlocked");
        store.unlock(Cancel::never()).expect("an open collection unlocks at once");
        // The writes' own `CreateItem` and `Delete`, with the value sent in
        // Brindle's encrypted session, read back through `oo7`'s.
        let monitor = support::Monitor::start(&bus.address);
        store.set(&name, &SecretValue::new("sk-real".into())).expect("set");
        assert_eq!(store.list().expect("list"), std::slice::from_ref(&name));
        assert_eq!(store.get_quietly(&name).expect("get").map(|v| v.expose().to_string()), Some("sk-real".into()));
        store.set(&name, &SecretValue::new("sk-new".into())).expect("replace");
        assert_eq!(store.get_quietly(&name).expect("get").map(|v| v.expose().to_string()), Some("sk-new".into()));
        store.delete(&name).expect("delete");
        store.delete(&name).expect("a second delete");
        assert_eq!(store.get_quietly(&name).expect("get"), None);
        let calls = monitor.calls_until_sentinel(&bus.address);
        assert!(calls.iter().any(|call| call == &format!("{COLLECTION_INTERFACE}.CreateItem")), "{calls:?}");
        assert!(calls.iter().any(|call| call == &format!("{ITEM_INTERFACE}.Delete")), "{calls:?}");
        assert!(!calls.iter().any(|call| call.starts_with(PROMPT_INTERFACE)), "a write prompted: {calls:?}");
        // The open collection is searched, and the monitor sees it: what
        // the locked test's "no `SearchItems`" would catch.
        assert!(calls.iter().any(|call| call == &format!("{COLLECTION_INTERFACE}.SearchItems")), "{calls:?}");
    }

    /// `secrets-unlock-on-request` 2.1: against gnome-keyring with its
    /// collection locked, every call but the unlock reads without a
    /// prompt. A monitor on the private bus sees every method call, and
    /// none is `Unlock`, `CreateCollection` or any call on a prompt
    /// object; reaching the service doesn't unlock the collection. Review
    /// S5: none is a `SearchItems` either, the service's or a
    /// collection's, which a provider may answer with its unlock dialog;
    /// the store's look reads the flag its last listing saved. Then a
    /// cancelled unlock creates its prompt object and dismisses it without
    /// ever showing it (no `Prompt` call), and the collection stays locked.
    /// Nothing here can show a dialog: the private bus has no prompter and
    /// starts nothing, and the daemon runs without a display.
    #[test]
    fn a_locked_collection_is_read_without_a_prompt_and_a_cancelled_unlock_is_dismissed() {
        let Some(bus) = support::Bus::start() else { return };
        let flag = super::super::held_flag::HeldFlag::memory(None);
        let store = super::super::Store::over(OsStore::on_bus(&bus.address), flag.clone());
        let name = SecretName::parse("brindle-test").unwrap();
        store.set(&name, &SecretValue::new("sk-real".into())).expect("set while open");
        assert_eq!(flag.load(), Some(true), "the set saved the flag");
        let item = store
            .backend_os()
            .quietly(async |reached| {
                let collection = default_collection(reached).await?.expect("the default collection");
                let items = collection.search_items(&attributes(&name)).await.map_err(dbus_error)?;
                Ok(OwnedObjectPath::from(items.first().expect("the item").path().to_owned()))
            })
            .expect("the item's path")
            .expect("a running provider");
        support::lock_default_collection(&bus.address);
        assert!(support::default_collection_locked(&bus.address), "the collection didn't lock");

        let monitor = support::Monitor::start(&bus.address);
        assert_eq!(store.available(), Ok(()));
        assert_eq!(store.is_open(), Ok(false));
        assert_eq!(store.list(), Err(StoreError::Locked), "a locked collection isn't listed");
        assert_eq!(store.look(), Ok(Seen::Locked { flag: Some(true) }), "the saved flag, not a search");
        assert_eq!(store.get_quietly(&name), Err(StoreError::Locked));
        assert_eq!(store.set(&name, &SecretValue::new("sk-2".into())), Err(StoreError::Locked));
        assert_eq!(store.delete(&name), Err(StoreError::Locked));
        let calls = monitor.calls_until_sentinel(&bus.address);
        for call in &calls {
            assert!(
                !call.starts_with(PROMPT_INTERFACE)
                    && !call.ends_with(".Unlock")
                    && !call.ends_with(".CreateCollection")
                    && !call.ends_with(".SearchItems"),
                "a quiet call prompted, unlocked or searched a locked collection: {call} in {calls:?}"
            );
        }
        assert!(calls.iter().any(|call| call == &format!("{SERVICE_INTERFACE}.ReadAlias")), "the monitor saw nothing: {calls:?}");
        assert!(support::default_collection_locked(&bus.address), "reaching the service unlocked the collection");
        assert_eq!(flag.load(), Some(true), "nothing changed the flag while locked");

        // S4 of the change's review: the writes' own calls, made past the
        // check on a locked collection (as when the provider locks it
        // between the two), show no prompt and answer locked.
        let monitor = support::Monitor::start(&bus.address);
        let (created, deleted) = store
            .backend_os()
            .quietly(async |reached| {
                let collection = default_collection(reached).await?.expect("the default collection");
                let created = create_item(reached, collection.path().to_owned().into(), &name, &SecretValue::new("sk-3".into())).await;
                Ok((created, delete_item(reached, item).await))
            })
            .expect("reaching the service")
            .expect("a running provider");
        assert_eq!((created, deleted), (Err(StoreError::Locked), Err(StoreError::Locked)));
        let calls = monitor.calls_until_sentinel(&bus.address);
        assert!(calls.iter().any(|call| call == &format!("{COLLECTION_INTERFACE}.CreateItem")), "{calls:?}");
        assert!(!calls.iter().any(|call| call == &format!("{PROMPT_INTERFACE}.Prompt")), "a write prompted: {calls:?}");
        assert!(support::default_collection_locked(&bus.address));

        let monitor = support::Monitor::start(&bus.address);
        let (canceller, cancel) = Cancel::pair();
        canceller.cancel();
        assert_eq!(store.unlock(cancel), Err(StoreError::Dismissed));
        let calls = monitor.calls_until_sentinel(&bus.address);
        assert!(calls.iter().any(|call| call == &format!("{SERVICE_INTERFACE}.Unlock")), "{calls:?}");
        assert!(calls.iter().any(|call| call == &format!("{PROMPT_INTERFACE}.Dismiss")), "{calls:?}");
        assert!(!calls.iter().any(|call| call == &format!("{PROMPT_INTERFACE}.Prompt")), "the prompt showed: {calls:?}");
        assert!(support::default_collection_locked(&bus.address));
    }

    /// No default collection (an empty keyring): nothing but the unlock
    /// makes one. The quiet calls find no secret and write nothing.
    #[test]
    fn with_no_default_collection_the_quiet_calls_make_none() {
        let Some(bus) = support::Bus::start_empty() else { return };
        let store = OsStore::on_bus(&bus.address);
        let name = SecretName::parse("brindle-test").unwrap();
        let monitor = support::Monitor::start(&bus.address);
        assert_eq!(store.is_open(), Ok(false));
        assert_eq!(store.list(), Ok(Vec::new()), "no collection: none held, and nothing searched");
        // S6 of the change's review: no collection is no open store.
        assert_eq!(store.get_quietly(&name), Err(StoreError::Locked));
        assert_eq!(store.set(&name, &SecretValue::new("v".into())), Err(StoreError::Locked));
        assert_eq!(store.delete(&name), Ok(()));
        let calls = monitor.calls_until_sentinel(&bus.address);
        assert!(
            !calls.iter().any(|call| call.ends_with(".CreateCollection") || call.starts_with(PROMPT_INTERFACE) || call.ends_with(".SearchItems")),
            "{calls:?}"
        );
    }

    /// A provider the bus could start but nobody has (as KWallet's
    /// `ksecretd`, which may open its wallet with a prompt of its own once
    /// started): no quiet call starts it. It counts as a locked store that
    /// isn't listed, so the look reads the saved flag, and the CLI's and
    /// the instance's writes answer locked. The unlock, the person's own
    /// ask, starts it; this keyring's login collection is open, so it
    /// shows no prompt. Nothing here can show a dialog: the keyring runs
    /// without a display, on a private bus with no prompter.
    #[test]
    fn only_the_unlock_starts_a_provider_the_bus_could_start() {
        let Some(bus) = support::Bus::start_activatable() else { return };
        let flag = super::super::held_flag::HeldFlag::memory(Some(true));
        let store = super::super::Store::over(OsStore::on_bus(&bus.address), flag.clone());
        let name = SecretName::parse("brindle-test").unwrap();
        assert_eq!(store.available(), Ok(()), "a provider the bus can start is a store");
        assert_eq!(store.is_open(), Ok(false));
        assert_eq!(store.list(), Err(StoreError::Locked));
        assert_eq!(store.look(), Ok(Seen::Locked { flag: Some(true) }), "the saved flag");
        assert_eq!(store.get_quietly(&name), Err(StoreError::Locked));
        assert_eq!(store.set(&name, &SecretValue::new("sk-1".into())), Err(StoreError::Locked));
        assert_eq!(store.delete(&name), Err(StoreError::Locked));
        assert!(!bus.keyring_started(), "a quiet call had the bus start the keyring");
        assert!(!support::secrets_owned(&bus.address), "a quiet call started a provider");
        assert_eq!(flag.load(), Some(true), "nothing changed the flag");

        store.unlock(Cancel::never()).expect("the unlock starts the keyring, whose collection is open");
        assert!(bus.keyring_started(), "the unlock didn't start the keyring");
        assert!(support::secrets_owned(&bus.address));
        let monitor = support::Monitor::start(&bus.address);
        assert_eq!(store.is_open(), Ok(true));
        store.set(&name, &SecretValue::new("sk-1".into())).expect("set once started");
        assert_eq!(store.list(), Ok(vec![name.clone()]));
        assert_eq!(store.get_quietly(&name).expect("get").map(|v| v.expose().to_string()), Some("sk-1".into()));
        let calls = monitor.calls_until_sentinel(&bus.address);
        assert!(!calls.iter().any(|call| call.starts_with(PROMPT_INTERFACE)), "{calls:?}");
    }

    /// N3: a value that isn't UTF-8 is unreadable, not silently changed.
    #[test]
    fn a_value_that_isnt_utf8_is_unreadable() {
        assert_eq!(utf8_value(b"sk-1").map(|value| value.expose().to_string()), Ok("sk-1".into()));
        assert!(matches!(utf8_value(&[0xff, 0xfe]), Err(StoreError::Failed(_))));
    }

    /// A bus with no Secret Service: no store.
    #[test]
    fn a_bus_with_no_secret_service_is_no_store() {
        let Some(bus) = support::Bus::start_without_keyring() else { return };
        let store = OsStore::on_bus(&bus.address);
        assert_eq!(store.available(), Err(Unavailable::NoSecretService));
    }

    mod support {
        use std::process::{Child, Command, Stdio};
        use std::sync::{Arc, Mutex};

        use futures::StreamExt as _;
        use oo7::zbus;

        use crate::test_support::bus::{Activatable, PrivateBus};
        use crate::test_support::capability::{Capability, skip};
        use crate::test_support::wait;

        /// A private session bus, and a keyring on it when asked; the
        /// keyring is killed before the bus goes, the one the bus started
        /// too.
        pub struct Bus {
            keyring: Option<Child>,
            bus: PrivateBus,
            pub address: String,
        }

        /// The file the keyring the bus starts writes its process id to,
        /// in the bus's directory: there once the bus started it.
        const STARTED: &str = "keyring-started";

        fn installed(program: &str) -> bool {
            Command::new(program).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok()
        }

        /// What the keyring starts with.
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum Keyring {
            None,
            /// A login collection, unlocked, the default.
            Login,
            /// No collection at all.
            Empty,
        }

        impl Bus {
            pub fn start() -> Option<Self> {
                Self::begin(Keyring::Login)
            }

            /// A bus that can start a keyring (with a login collection,
            /// unlocked, the default) on the first call to the Secret
            /// Service's name, and hasn't.
            pub fn start_activatable() -> Option<Self> {
                if !installed("gnome-keyring-daemon") {
                    skip(Capability::SecretService, "needs gnome-keyring-daemon");
                    return None;
                }
                let bus = PrivateBus::start_activating("secrets-activatable-bus", |dir| {
                    let (home, runtime) = (dir.join("home"), dir.join("run"));
                    std::fs::create_dir_all(home.join(".local/share/keyrings")).expect("the keyring's directory");
                    std::fs::create_dir_all(&runtime).expect("the runtime directory");
                    std::fs::write(dir.join("password"), "brindle-test").expect("the login password");
                    // As `begin`'s keyring, with no display, on the bus that
                    // started it; it records its process id, which also
                    // tells the test it was started.
                    let script = format!(
                        "#!/bin/sh\n\
                         echo $$ > '{dir}/{STARTED}'\n\
                         unset DISPLAY WAYLAND_DISPLAY\n\
                         export DBUS_SESSION_BUS_ADDRESS=\"$DBUS_STARTER_ADDRESS\"\n\
                         export HOME='{home}' XDG_DATA_HOME='{home}/.local/share' XDG_RUNTIME_DIR='{runtime}'\n\
                         exec gnome-keyring-daemon --foreground --components=secrets --unlock < '{dir}/password' > /dev/null 2>&1\n",
                        dir = dir.display(),
                        home = home.display(),
                        runtime = runtime.display(),
                    );
                    let exec = dir.join("start-keyring.sh");
                    std::fs::write(&exec, script).expect("the keyring's start script");
                    let mut permissions = std::fs::metadata(&exec).expect("the script").permissions();
                    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
                    std::fs::set_permissions(&exec, permissions).expect("the script's mode");
                    vec![Activatable { name: super::SERVICE, exec }]
                })?;
                let address = bus.address.clone();
                Some(Self { keyring: None, bus, address })
            }

            /// Whether the bus has started the keyring it can start.
            pub fn keyring_started(&self) -> bool {
                self.bus.dir.join(STARTED).exists()
            }

            pub fn start_empty() -> Option<Self> {
                Self::begin(Keyring::Empty)
            }

            pub fn start_without_keyring() -> Option<Self> {
                Self::begin(Keyring::None)
            }

            fn begin(keyring: Keyring) -> Option<Self> {
                if keyring != Keyring::None && (!installed("gnome-keyring-daemon") || !installed("busctl")) {
                    skip(Capability::SecretService, "needs gnome-keyring-daemon and busctl");
                    return None;
                }
                let bus = PrivateBus::start("secrets-bus")?;
                let address = bus.address.clone();
                let mut this = Self { keyring: None, bus, address };
                if keyring != Keyring::None {
                    let home = this.bus.dir.join("home");
                    let runtime = this.bus.dir.join("run");
                    std::fs::create_dir_all(home.join(".local/share/keyrings")).expect("the keyring's directory");
                    std::fs::create_dir_all(&runtime).expect("the runtime directory");
                    // `--unlock` reads the login password from stdin until it
                    // closes, and makes the login collection with it,
                    // unlocked; an empty one makes none. No display: no
                    // prompt could find a screen, and the private bus has
                    // no prompter to show one.
                    let mut command = Command::new("gnome-keyring-daemon");
                    command
                        .args(["--foreground", "--components=secrets"])
                        .env("DBUS_SESSION_BUS_ADDRESS", &this.address)
                        .env("HOME", &home)
                        .env("XDG_DATA_HOME", home.join(".local/share"))
                        .env("XDG_RUNTIME_DIR", &runtime)
                        .env_remove("DISPLAY")
                        .env_remove("WAYLAND_DISPLAY")
                        .stdout(Stdio::null())
                        .stderr(Stdio::null());
                    if keyring == Keyring::Login {
                        command.arg("--unlock").stdin(Stdio::piped());
                    } else {
                        command.stdin(Stdio::null());
                    }
                    let mut daemon = command.spawn().expect("gnome-keyring-daemon");
                    if let Some(mut password) = daemon.stdin.take() {
                        std::io::Write::write_all(&mut password, b"brindle-test").expect("the login password");
                    }
                    this.keyring = Some(daemon);
                    let address = this.address.clone();
                    if !wait::eventually(std::time::Duration::from_secs(10), || owner_of_secrets(&address)) {
                        skip(Capability::SecretService, "gnome-keyring-daemon didn't take the Secret Service's name");
                        return None;
                    }
                }
                Some(this)
            }
        }

        /// Whether a program owns `org.freedesktop.secrets` on the bus.
        fn owner_of_secrets(address: &str) -> bool {
            Command::new("busctl")
                .args(["--address", address, "status", "org.freedesktop.secrets"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        }

        impl Drop for Bus {
            fn drop(&mut self) {
                if let Some(keyring) = self.keyring.as_mut() {
                    let _ = keyring.kill();
                    let _ = keyring.wait();
                }
                // The bus's own child, not this process's: killed by its id.
                if let Ok(pid) = std::fs::read_to_string(self.bus.dir.join(STARTED)) {
                    let _ = Command::new("kill").arg(pid.trim()).stdout(Stdio::null()).stderr(Stdio::null()).status();
                }
            }
        }

        /// Whether anything owns the Secret Service's name, asked of the
        /// bus alone (`NameHasOwner`, which starts nothing).
        pub fn secrets_owned(address: &str) -> bool {
            futures::executor::block_on(async {
                let connection = connect(address).await;
                let bus = zbus::fdo::DBusProxy::new(&connection).await.expect("the bus's proxy");
                let name = zbus::names::WellKnownName::from_static_str_unchecked(super::SERVICE);
                bus.name_has_owner(name.into()).await.expect("NameHasOwner")
            })
        }

        async fn connect(address: &str) -> zbus::Connection {
            zbus::connection::Builder::address(address).build().await.expect("the private bus")
        }

        /// The default collection's path.
        async fn default_path(connection: &zbus::Connection) -> zbus::OwnedObjectPath {
            let reply = connection
                .call_method(Some(super::SERVICE), super::SERVICE_PATH, Some(super::SERVICE_INTERFACE), "ReadAlias", &"default")
                .await
                .expect("ReadAlias");
            reply.body().deserialize().expect("a path")
        }

        /// Locks the default collection through the service's `Lock`,
        /// which gnome-keyring does with no prompt.
        pub fn lock_default_collection(address: &str) {
            futures::executor::block_on(async {
                let connection = connect(address).await;
                let path = default_path(&connection).await;
                let reply = connection
                    .call_method(Some(super::SERVICE), super::SERVICE_PATH, Some(super::SERVICE_INTERFACE), "Lock", &(vec![path],))
                    .await
                    .expect("Lock");
                let (_, prompt): (Vec<zbus::OwnedObjectPath>, zbus::OwnedObjectPath) =
                    reply.body().deserialize().expect("Lock's answer");
                assert_eq!(prompt.as_str(), "/", "locking asked for a prompt");
            });
        }

        /// The default collection's `Locked` property.
        pub fn default_collection_locked(address: &str) -> bool {
            futures::executor::block_on(async {
                let connection = connect(address).await;
                let path = default_path(&connection).await;
                let collection = zbus::Proxy::new(&connection, super::SERVICE, path, "org.freedesktop.Secret.Collection")
                    .await
                    .expect("the collection");
                collection.get_property::<bool>("Locked").await.expect("Locked")
            })
        }

        /// A bus monitor (`BecomeMonitor`) recording each method call as
        /// `INTERFACE.MEMBER`, on a thread of its own until the bus goes.
        pub struct Monitor {
            calls: Arc<Mutex<Vec<String>>>,
        }

        /// The member of the call that ends a [`Monitor::calls_until_sentinel`].
        const SENTINEL: &str = "org.freedesktop.DBus.Peer.Ping";

        impl Monitor {
            pub fn start(address: &str) -> Self {
                let calls = Arc::new(Mutex::new(Vec::new()));
                let (ready, started) = std::sync::mpsc::channel();
                let (address, seen) = (address.to_string(), calls.clone());
                std::thread::spawn(move || {
                    futures::executor::block_on(async move {
                        let connection = connect(&address).await;
                        let monitoring = zbus::fdo::MonitoringProxy::new(&connection).await.expect("the monitoring proxy");
                        monitoring.become_monitor(&[], 0).await.expect("BecomeMonitor");
                        let mut messages = zbus::MessageStream::from(&connection);
                        let _ = ready.send(());
                        while let Some(Ok(message)) = messages.next().await {
                            if message.message_type() != zbus::message::Type::MethodCall {
                                continue;
                            }
                            let header = message.header();
                            let interface = header.interface().map(|i| i.to_string()).unwrap_or_default();
                            let member = header.member().map(|m| m.to_string()).unwrap_or_default();
                            seen.lock().expect("the calls").push(format!("{interface}.{member}"));
                        }
                    });
                });
                started.recv().expect("the monitor started");
                Self { calls }
            }

            /// Every call the monitor saw before a `Ping` this sends to the
            /// Secret Service last, which marks the end.
            pub fn calls_until_sentinel(&self, address: &str) -> Vec<String> {
                futures::executor::block_on(async {
                    let connection = connect(address).await;
                    let _ = connection
                        .call_method(Some(super::SERVICE), super::SERVICE_PATH, Some("org.freedesktop.DBus.Peer"), "Ping", &())
                        .await;
                });
                let seen = |calls: &Vec<String>| calls.iter().any(|call| call == SENTINEL);
                assert!(
                    wait::eventually(std::time::Duration::from_secs(10), || seen(&self.calls.lock().expect("the calls"))),
                    "the monitor never saw the sentinel"
                );
                let calls = self.calls.lock().expect("the calls");
                calls.iter().take_while(|call| *call != SENTINEL).cloned().collect()
            }
        }
    }
}
