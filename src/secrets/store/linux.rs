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
//! - `has_secrets` and `list` use the service's `SearchItems`, which
//!   answers with locked items' paths and attributes without unlocking;
//! - `get_quietly`, `set` and `delete` read the collection's `Locked`
//!   property first, and answer [`StoreError::Locked`] rather than call
//!   `GetSecret`, `CreateItem` or `Delete` on a locked one, any of which a
//!   provider may answer with a prompt.
//!
//! The unlock calls the service's `Unlock` (or `CreateCollection`, when
//! there is no default collection) itself rather than through `oo7`, which
//! keeps the prompt to itself: that way a workstation lock can `Dismiss`
//! the prompt object and close its dialog.

use std::collections::HashMap;
use std::sync::Arc;

use futures::StreamExt as _;
use futures::future::Either;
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
const ITEM_INTERFACE: &str = "org.freedesktop.Secret.Item";
const PROMPT_INTERFACE: &str = "org.freedesktop.Secret.Prompt";
/// The default collection's alias.
const DEFAULT: &str = "default";
/// How long a method call may take before it fails; a prompt's answer is a
/// signal, which this doesn't bound.
const CALL_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

/// The Secret Service as reached: the bus connection and `oo7`'s session
/// on it.
struct Reached {
    connection: zbus::Connection,
    service: oo7::dbus::Service,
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

    /// Runs `call` on the service, reaching it first if need be. The lock
    /// is held only while reaching, so a prompt that shows doesn't hold
    /// back the calls that never prompt.
    fn with<T>(&self, call: impl AsyncFnOnce(&Reached) -> Result<T, StoreError>) -> Result<T, StoreError> {
        futures::executor::block_on(async {
            let reached = {
                let kept = self.reached.lock().clone();
                match kept {
                    Some(reached) => reached,
                    None => {
                        let reached = Arc::new(self.reach().await?);
                        *self.reached.lock() = Some(reached.clone());
                        reached
                    }
                }
            };
            let done = call(&reached).await;
            // A service that went away is reached afresh next time.
            if let Err(StoreError::Unavailable(_)) = &done {
                let mut kept = self.reached.lock();
                if kept.as_ref().is_some_and(|kept| Arc::ptr_eq(kept, &reached)) {
                    *kept = None;
                }
            }
            done
        })
    }

    /// Connects and opens a session. Neither unlocks nor looks up, let
    /// alone makes, a collection.
    async fn reach(&self) -> Result<Reached, StoreError> {
        let connection = self.bus().await.map_err(zbus_error)?;
        let service = oo7::dbus::Service::new_with_connection(&connection).await.map_err(dbus_error)?;
        Ok(Reached { connection, service })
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
    /// `env-secrets`, S2 of its review), and it activates no provider.
    pub fn available(&self) -> Result<(), Unavailable> {
        futures::executor::block_on(async {
            let Ok(connection) = self.bus().await else { return Err(Unavailable::NoSecretService) };
            let asked = |error: zbus::Error| Unavailable::StoreFailed(format!("asking the session bus for the Secret Service: {error}"));
            let bus = zbus::fdo::DBusProxy::new(&connection).await.map_err(asked)?;
            let name = zbus::names::WellKnownName::from_static_str_unchecked(SERVICE);
            if bus.name_has_owner(name.into()).await.map_err(|error| asked(error.into()))? {
                return Ok(());
            }
            let activatable = bus.list_activatable_names().await.map_err(|error| asked(error.into()))?;
            if activatable.iter().any(|name| name.as_str() == SERVICE) { Ok(()) } else { Err(Unavailable::NoSecretService) }
        })
    }

    /// Unlocks the default collection: the provider's prompt, dismissed
    /// once `cancel` fires. With no default collection, makes one, which
    /// prompts for its password; the person asked, so the store can be
    /// written.
    pub fn unlock(&self, cancel: Cancel) -> Result<(), StoreError> {
        self.with(async |reached| {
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
    /// property only.
    pub fn is_open(&self) -> Result<bool, StoreError> {
        self.with(async |reached| match default_collection(reached).await? {
            Some(collection) => Ok(!collection.is_locked().await.map_err(dbus_error)?),
            None => Ok(false),
        })
    }

    /// Whether any collection holds an item of Brindle's, locked or not.
    pub fn has_secrets(&self) -> Result<bool, StoreError> {
        self.with(async |reached| {
            let (unlocked, locked) = search(reached).await?;
            Ok(!unlocked.is_empty() || !locked.is_empty())
        })
    }

    /// The names of Brindle's items, locked ones too. An item whose
    /// attributes the provider keeps back while locked isn't named.
    pub fn list(&self) -> Result<Vec<SecretName>, StoreError> {
        let mut names = self.with(async |reached| {
            let (unlocked, locked) = search(reached).await?;
            let mut names = Vec::new();
            for path in unlocked.into_iter().chain(locked) {
                let item = zbus::proxy::Builder::<zbus::Proxy>::new(&reached.connection)
                    .destination(SERVICE)
                    .path(path)
                    .interface(ITEM_INTERFACE)
                    .cache_properties(zbus::proxy::CacheProperties::No)
                    .build()
                    .await
                    .map_err(zbus_error)?;
                let attributes: HashMap<String, String> = item.get_property("Attributes").await.map_err(zbus_error)?;
                if let Some(name) = attributes.get(NAME).and_then(|name| SecretName::parse(name).ok()) {
                    names.push(name);
                }
            }
            Ok(names)
        })?;
        names.sort();
        names.dedup();
        Ok(names)
    }

    pub fn get_quietly(&self, name: &SecretName) -> Result<Option<SecretValue>, StoreError> {
        self.with(async |reached| {
            let Some(collection) = default_collection(reached).await? else { return Ok(None) };
            if collection.is_locked().await.map_err(dbus_error)? {
                return Err(StoreError::Locked);
            }
            let items = collection.search_items(&attributes(name)).await.map_err(dbus_error)?;
            let Some(item) = items.into_iter().next() else { return Ok(None) };
            Ok(Some(item.secret().await.map_err(dbus_error)?))
        })
        .and_then(|secret| secret.map(|secret| utf8_value(secret.as_bytes())).transpose())
    }

    /// Writes into the open default collection. With none, or a locked one,
    /// [`StoreError::Locked`]: making or unlocking it is the unlock's.
    pub fn set(&self, name: &SecretName, value: &SecretValue) -> Result<(), StoreError> {
        let label = format!("Brindle secret {name}");
        self.with(async |reached| {
            let Some(collection) = default_collection(reached).await? else { return Err(StoreError::Locked) };
            if collection.is_locked().await.map_err(dbus_error)? {
                return Err(StoreError::Locked);
            }
            collection.create_item(&label, &attributes(name), value.expose(), true, None).await.map_err(dbus_error)?;
            Ok(())
        })
    }

    pub fn delete(&self, name: &SecretName) -> Result<(), StoreError> {
        self.with(async |reached| {
            let Some(collection) = default_collection(reached).await? else { return Ok(()) };
            if collection.is_locked().await.map_err(dbus_error)? {
                return Err(StoreError::Locked);
            }
            for item in collection.search_items(&attributes(name)).await.map_err(dbus_error)? {
                item.delete(None).await.map_err(dbus_error)?;
            }
            Ok(())
        })
    }

    /// The provider keeps its own lock: nothing to forget.
    pub fn forget(&self) {}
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

/// The service's `SearchItems` for Brindle's items: unlocked and locked
/// paths. It has no prompt.
async fn search(reached: &Reached) -> Result<(Vec<OwnedObjectPath>, Vec<OwnedObjectPath>), StoreError> {
    let attributes = HashMap::from([APPLICATION]);
    let reply = service_call(reached, "SearchItems", &(attributes,)).await?;
    reply.body().deserialize().map_err(zbus_error)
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
        assert_eq!(store.has_secrets(), Ok(false));
        assert_eq!(store.is_open(), Ok(true), "the login collection starts unlocked");
        store.unlock(Cancel::never()).expect("an open collection unlocks at once");
        store.set(&name, &SecretValue::new("sk-real".into())).expect("set");
        assert_eq!(store.has_secrets(), Ok(true));
        assert_eq!(store.list().expect("list"), std::slice::from_ref(&name));
        assert_eq!(store.get_quietly(&name).expect("get").map(|v| v.expose().to_string()), Some("sk-real".into()));
        store.set(&name, &SecretValue::new("sk-new".into())).expect("replace");
        assert_eq!(store.get_quietly(&name).expect("get").map(|v| v.expose().to_string()), Some("sk-new".into()));
        store.delete(&name).expect("delete");
        store.delete(&name).expect("a second delete");
        assert_eq!(store.get_quietly(&name).expect("get"), None);
    }

    /// `secrets-unlock-on-request` 2.1: against gnome-keyring with its
    /// collection locked, every call but the unlock reads without a
    /// prompt. A monitor on the private bus sees every method call, and
    /// none is `Unlock`, `CreateCollection` or any call on a prompt
    /// object; reaching the service doesn't unlock the collection. Then a
    /// cancelled unlock creates its prompt object and dismisses it without
    /// ever showing it (no `Prompt` call), and the collection stays locked.
    /// Nothing here can show a dialog: the private bus has no prompter and
    /// starts nothing, and the daemon runs without a display.
    #[test]
    fn a_locked_collection_is_read_without_a_prompt_and_a_cancelled_unlock_is_dismissed() {
        let Some(bus) = support::Bus::start() else { return };
        let store = OsStore::on_bus(&bus.address);
        let name = SecretName::parse("brindle-test").unwrap();
        store.set(&name, &SecretValue::new("sk-real".into())).expect("set while open");
        support::lock_default_collection(&bus.address);
        assert!(support::default_collection_locked(&bus.address), "the collection didn't lock");

        let monitor = support::Monitor::start(&bus.address);
        assert_eq!(store.available(), Ok(()));
        assert_eq!(store.is_open(), Ok(false));
        assert_eq!(store.has_secrets(), Ok(true), "found while locked");
        let listed = store.list().expect("list while locked");
        assert_eq!(store.get_quietly(&name), Err(StoreError::Locked));
        assert_eq!(store.set(&name, &SecretValue::new("sk-2".into())), Err(StoreError::Locked));
        assert_eq!(store.delete(&name), Err(StoreError::Locked));
        let calls = monitor.calls_until_sentinel(&bus.address);
        for call in &calls {
            assert!(
                !call.starts_with(PROMPT_INTERFACE) && !call.ends_with(".Unlock") && !call.ends_with(".CreateCollection"),
                "a quiet call prompted or unlocked: {call} in {calls:?}"
            );
        }
        assert!(calls.iter().any(|call| call.ends_with(".SearchItems")), "the monitor saw nothing: {calls:?}");
        assert!(support::default_collection_locked(&bus.address), "reaching the service unlocked the collection");
        // gnome-keyring gives locked items' attributes: the name is listed.
        assert_eq!(listed, std::slice::from_ref(&name));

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
        assert_eq!(store.has_secrets(), Ok(false));
        assert_eq!(store.list(), Ok(Vec::new()));
        assert_eq!(store.get_quietly(&name), Ok(None));
        assert_eq!(store.set(&name, &SecretValue::new("v".into())), Err(StoreError::Locked));
        assert_eq!(store.delete(&name), Ok(()));
        let calls = monitor.calls_until_sentinel(&bus.address);
        assert!(!calls.iter().any(|call| call.ends_with(".CreateCollection") || call.starts_with(PROMPT_INTERFACE)), "{calls:?}");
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

        use crate::test_support::bus::PrivateBus;
        use crate::test_support::capability::{Capability, skip};
        use crate::test_support::wait;

        /// A private session bus, and a keyring on it when asked; the
        /// keyring is killed before the bus goes.
        pub struct Bus {
            keyring: Option<Child>,
            bus: PrivateBus,
            pub address: String,
        }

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
            }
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
