//! The Linux store: the freedesktop Secret Service through `oo7`'s
//! `Keyring::host()`, whichever provider owns the bus name (OpenSpec change
//! `env-secrets`, decision 3). Never `Keyring::new()`, whose sandbox path
//! falls back to a file keyring.
//!
//! Each secret is an item of the default collection, labelled `Brindle
//! secret <name>`, with the attributes `application=brindle` and
//! `brindle-secret=<name>`. `oo7` is async: each call blocks on it here.

use std::collections::HashMap;

use oo7::zbus;
use parking_lot::Mutex;

use super::StoreError;
use crate::secrets::lock::Unavailable;
use crate::secrets::names::{SecretName, SecretValue};

/// The attribute every item of Brindle's carries.
const APPLICATION: (&str, &str) = ("application", "brindle");
/// The attribute naming the secret.
const NAME: &str = "brindle-secret";
/// The Secret Service's bus name.
const SERVICE: &str = "org.freedesktop.secrets";

/// The Secret Service, reached once and kept.
pub struct OsStore {
    keyring: Mutex<Option<oo7::Keyring>>,
    /// A private bus's address in place of the session bus: the
    /// real-process test's.
    #[cfg(test)]
    address: Option<String>,
}

impl OsStore {
    pub fn new() -> Self {
        Self {
            keyring: Mutex::new(None),
            #[cfg(test)]
            address: None,
        }
    }

    /// The store on the bus at `address`.
    #[cfg(test)]
    fn on_bus(address: &str) -> Self {
        Self { keyring: Mutex::new(None), address: Some(address.to_string()) }
    }

    /// Runs `call` on the keyring, reaching the service first if need be.
    /// The lock is held across the call on purpose: store calls run one at
    /// a time, each on its own background thread's `block_on`.
    #[allow(clippy::await_holding_lock, reason = "serialises store calls; each blocks its own thread, never an executor")]
    fn with<T>(&self, call: impl AsyncFnOnce(&oo7::Keyring) -> Result<T, oo7::Error>) -> Result<T, StoreError> {
        futures::executor::block_on(async {
            let mut kept = self.keyring.lock();
            if kept.is_none() {
                *kept = Some(self.reach().await.map_err(|error| store_error(&error))?);
            }
            let keyring = kept.as_ref().expect("reached just above");
            let done = call(keyring).await.map_err(|error| store_error(&error));
            // A service that went away is reached afresh next time.
            if let Err(StoreError::Unavailable(_)) = &done {
                *kept = None;
            }
            done
        })
    }

    async fn reach(&self) -> Result<oo7::Keyring, oo7::Error> {
        #[cfg(test)]
        if let Some(address) = &self.address {
            let connection = zbus::connection::Builder::address(address.as_str())
                .build()
                .await
                .map_err(|error| oo7::Error::DBus(oo7::dbus::Error::ZBus(error)))?;
            return oo7::Keyring::host_with_connection(connection).await;
        }
        oo7::Keyring::host().await
    }

    /// The session bus (or the test's private one), for the availability
    /// check alone.
    async fn bus(&self) -> zbus::Result<zbus::Connection> {
        #[cfg(test)]
        if let Some(address) = &self.address {
            return zbus::connection::Builder::address(address.as_str()).build().await;
        }
        zbus::Connection::session().await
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

    pub fn unlock(&self) -> Result<(), StoreError> {
        self.with(async |keyring| keyring.unlock().await)
    }

    pub fn list(&self) -> Result<Vec<SecretName>, StoreError> {
        let mut names = self.with(async |keyring| {
            let items = keyring.search_items(&HashMap::from([APPLICATION])).await?;
            let mut names = Vec::new();
            for item in items {
                let attributes = item.attributes().await?;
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

    pub fn get(&self, name: &SecretName) -> Result<Option<SecretValue>, StoreError> {
        self.with(async |keyring| {
            let items = keyring.search_items(&attributes(name)).await?;
            let Some(item) = items.into_iter().next() else { return Ok(None) };
            Ok(Some(item.secret().await?))
        })
        .and_then(|secret| secret.map(|secret| utf8_value(secret.as_bytes())).transpose())
    }

    pub fn set(&self, name: &SecretName, value: &SecretValue) -> Result<(), StoreError> {
        let label = format!("Brindle secret {name}");
        self.with(async |keyring| keyring.create_item(&label, &attributes(name), value.expose(), true).await)
    }

    pub fn delete(&self, name: &SecretName) -> Result<(), StoreError> {
        self.with(async |keyring| keyring.delete(&attributes(name)).await)
    }

    /// The provider keeps its own lock: nothing to forget.
    pub fn forget(&self) {}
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
        assert!(store.keyring.lock().is_none(), "the check reached the keyring");
        store.unlock().expect("unlock");
        store.set(&name, &SecretValue::new("sk-real".into())).expect("set");
        assert_eq!(store.list().expect("list"), std::slice::from_ref(&name));
        assert_eq!(store.get(&name).expect("get").map(|v| v.expose().to_string()), Some("sk-real".into()));
        store.set(&name, &SecretValue::new("sk-new".into())).expect("replace");
        assert_eq!(store.get(&name).expect("get").map(|v| v.expose().to_string()), Some("sk-new".into()));
        store.delete(&name).expect("delete");
        store.delete(&name).expect("a second delete");
        assert_eq!(store.get(&name).expect("get"), None);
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

        impl Bus {
            pub fn start() -> Option<Self> {
                Self::begin(true)
            }

            pub fn start_without_keyring() -> Option<Self> {
                Self::begin(false)
            }

            fn begin(keyring: bool) -> Option<Self> {
                if keyring && (!installed("gnome-keyring-daemon") || !installed("busctl")) {
                    skip(Capability::SecretService, "needs gnome-keyring-daemon and busctl");
                    return None;
                }
                let bus = PrivateBus::start("secrets-bus")?;
                let address = bus.address.clone();
                let mut this = Self { keyring: None, bus, address };
                if keyring {
                    let home = this.bus.dir.join("home");
                    let runtime = this.bus.dir.join("run");
                    std::fs::create_dir_all(home.join(".local/share/keyrings")).expect("the keyring's directory");
                    std::fs::create_dir_all(&runtime).expect("the runtime directory");
                    // `--unlock` reads the login password from stdin until it
                    // closes, and makes the login collection with it,
                    // unlocked; an empty one makes none.
                    let mut daemon = Command::new("gnome-keyring-daemon")
                        .args(["--foreground", "--components=secrets", "--unlock"])
                        .env("DBUS_SESSION_BUS_ADDRESS", &this.address)
                        .env("HOME", &home)
                        .env("XDG_DATA_HOME", home.join(".local/share"))
                        .env("XDG_RUNTIME_DIR", &runtime)
                        .stdin(Stdio::piped())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                        .expect("gnome-keyring-daemon");
                    let mut password = daemon.stdin.take().expect("its stdin");
                    std::io::Write::write_all(&mut password, b"brindle-test").expect("the login password");
                    drop(password);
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
    }
}
