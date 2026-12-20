//! Workstation locks on Linux: systemd-logind's `Lock` signal, and a
//! `LockedHint` turned true, for the session Brindle runs in, over the
//! system bus with Brindle's own `zbus` (OpenSpec change `env-secrets`,
//! decision 5). Without logind there is nothing to watch, and an unlock
//! lasts the run.

use std::collections::HashMap;

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use zbus::zvariant::{OwnedObjectPath, OwnedValue};
use zbus::{Connection, MatchRule, MessageStream, Proxy};

const LOGIND: &str = "org.freedesktop.login1";
const SESSION: &str = "org.freedesktop.login1.Session";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

pub fn watch() -> UnboundedReceiver<()> {
    let (tx, rx) = unbounded();
    let started = std::thread::Builder::new().name("workstation-lock".into()).spawn(move || {
        futures::executor::block_on(async move {
            let watched = match Connection::system().await {
                Ok(connection) => run(&connection, &tx).await,
                Err(error) => Err(error),
            };
            if let Err(error) = watched {
                log::debug!("not watching for workstation locks: {error}");
            }
        });
    });
    if let Err(error) = started {
        log::warn!("not watching for workstation locks: starting a thread: {error}");
    }
    rx
}

/// Sends `()` on `tx` for each lock of this session, until the bus or
/// the receiver goes.
async fn run(connection: &Connection, tx: &UnboundedSender<()>) -> zbus::Result<()> {
    let manager = Proxy::new(connection, LOGIND, "/org/freedesktop/login1", "org.freedesktop.login1.Manager").await?;
    let session: OwnedObjectPath = match manager.call("GetSession", &("auto",)).await {
        Ok(path) => path,
        Err(_) => manager.call("GetSessionByPID", &(std::process::id(),)).await?,
    };
    let rule = |interface: &'static str, member: &'static str| -> zbus::Result<MatchRule<'static>> {
        Ok(MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender(LOGIND)?
            .path(session.clone())?
            .interface(interface)?
            .member(member)?
            .build())
    };
    let locks = MessageStream::for_match_rule(rule(SESSION, "Lock")?, connection, None).await?;
    let changes = MessageStream::for_match_rule(rule(PROPERTIES, "PropertiesChanged")?, connection, None).await?;
    let mut signals = futures::stream::select(locks, changes);
    while let Some(message) = signals.next().await {
        let Ok(message) = message else { continue };
        let header = message.header();
        let member = header.member().map(|member| member.as_str().to_string()).unwrap_or_default();
        let locked_hint = if member == "PropertiesChanged" {
            message
                .body()
                .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
                .ok()
                .filter(|(interface, _, _)| interface == SESSION)
                .and_then(|(_, changed, _)| changed.get("LockedHint").and_then(|value| bool::try_from(value).ok()))
        } else {
            None
        };
        if super::logind_locked(&member, locked_hint) && tx.unbounded_send(()).is_err() {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use zbus::zvariant::{ObjectPath, Value};

    use super::*;
    use crate::test_support::bus::PrivateBus;
    use crate::test_support::wait;

    /// A logind of the test's own: its manager names one session.
    struct Logind;

    #[zbus::interface(name = "org.freedesktop.login1.Manager")]
    impl Logind {
        #[zbus(name = "GetSession")]
        fn get_session(&self, _id: &str) -> OwnedObjectPath {
            OwnedObjectPath::try_from("/org/freedesktop/login1/session/c1").expect("a path")
        }
    }

    /// Whether the watcher, on a private bus where a fake logind serves
    /// one session, hears a lock while `emit` signals on that session
    /// (again until heard, since the watcher subscribes on its own thread).
    /// `None` without `dbus-daemon`.
    fn heard(emit: impl Fn(&Connection, &ObjectPath<'_>) -> zbus::Result<()>) -> Option<bool> {
        let bus = PrivateBus::start("session-lock-bus")?;
        let address = bus.address.clone();
        let logind = futures::executor::block_on(async {
            zbus::connection::Builder::address(address.as_str())?
                .name(LOGIND)?
                .serve_at("/org/freedesktop/login1", Logind)?
                .build()
                .await
        })
        .expect("logind's connection");
        let (tx, mut rx) = unbounded();
        let watcher = std::thread::spawn(move || {
            futures::executor::block_on(async move {
                let client = zbus::connection::Builder::address(address.as_str())?.build().await?;
                run(&client, &tx).await
            })
        });
        let path = ObjectPath::try_from("/org/freedesktop/login1/session/c1").expect("a path");
        let heard = wait::eventually(Duration::from_secs(10), || {
            emit(&logind, &path).expect("the signal");
            matches!(rx.try_recv(), Ok(()))
        });
        drop(rx);
        drop(logind);
        // The bus goes, which ends the watcher's stream.
        drop(bus);
        let _ = watcher.join();
        Some(heard)
    }

    #[test]
    fn a_lock_signal_on_the_bus_is_a_lock() {
        let lock = |logind: &Connection, path: &ObjectPath<'_>| {
            futures::executor::block_on(logind.emit_signal(None::<()>, path, SESSION, "Lock", &()))
        };
        assert_ne!(heard(lock), Some(false));
    }

    #[test]
    fn a_locked_hint_turned_true_on_the_bus_is_a_lock() {
        let hint = |logind: &Connection, path: &ObjectPath<'_>| {
            let changed: HashMap<&str, Value<'_>> = HashMap::from([("LockedHint", Value::from(true))]);
            let body = (SESSION, changed, Vec::<String>::new());
            futures::executor::block_on(logind.emit_signal(None::<()>, path, PROPERTIES, "PropertiesChanged", &body))
        };
        assert_ne!(heard(hint), Some(false));
    }
}
