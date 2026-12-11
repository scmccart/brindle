//! The background indicator on Linux: a StatusNotifierItem with a
//! dbusmenu menu on the session bus, and a desktop notification where no
//! StatusNotifierItem host runs; the tray's detached start and daemon step.
//!
//! Everything D-Bus runs on zbus's own executor thread; the tray's loop
//! waits on [`Indicator::next`], which the item's and menu's handlers, the
//! notification server's signals and the poll thread's [`Waker`] all feed
//! through one channel.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::os::fd::AsRawFd as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use brindle_remote_protocol::scope;
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::executor::block_on;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, StructureBuilder, Value};
use zbus::{Connection, MatchRule, MessageStream};

use super::Event;
use crate::tray::model::{End, Mnemonic, Notice, Pick, Row, View, menu_text, notice_for};
use crate::tray::start::{ATTENTION_ICON_NAME, GLYPHS, ICON_NAME};

/// This platform shows an indicator.
pub const SUPPORTED: bool = true;

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";

/// Wakes the tray's loop from the poll thread.
#[derive(Clone)]
pub struct Waker(UnboundedSender<Inner>);

impl Waker {
    pub fn wake(&self) {
        self.0.unbounded_send(Inner::Woken).ok();
    }
}

/// What reaches the loop.
enum Inner {
    Woken,
    Pick(Pick),
    /// The watcher came or went, or a host registered.
    Desktop,
    /// The notification server's signals about ours.
    Action { id: u32, action: String },
    Token { id: u32, token: String },
    Closed { id: u32 },
}

/// What the item and its menu show, read by their handlers on zbus's
/// thread.
struct Shared {
    view: View,
    /// The menu's entries by id, rebuilt with each view.
    entries: Vec<Entry>,
    revision: u32,
    /// The activation token the host provided before its `Activate`.
    token: Option<String>,
    tx: UnboundedSender<Inner>,
}

/// One dbusmenu entry: its id, parent, properties and what clicking it picks.
struct Entry {
    id: i32,
    parent: i32,
    properties: Vec<(&'static str, Prop)>,
    pick: Option<Pick>,
}

#[derive(Clone)]
enum Prop {
    Text(String),
    Flag(bool),
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// How the indicator shows itself now.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// A StatusNotifierItem host is registered: the item.
    Item,
    /// None is: the fallback notification.
    Notification,
}

/// The indicator: the item and its menu, or the fallback notification.
pub struct Indicator {
    connection: Connection,
    shared: Arc<Mutex<Shared>>,
    rx: UnboundedReceiver<Inner>,
    tx: UnboundedSender<Inner>,
    name: String,
    mode: Mode,
    /// What it last showed.
    shown: View,
    /// The fallback notification on screen, and the activation token its
    /// server gave for a click on it.
    notification: Option<u32>,
    notification_token: Option<String>,
}

impl Indicator {
    /// Connects to the session bus, serves the item and its menu, and
    /// registers with the watcher if there is one. The glyphs are written
    /// under `icons`, which the item names to the panel.
    pub fn new(icons: &Path) -> io::Result<Indicator> {
        let theme_path = write_icons(icons);
        let (tx, rx) = unbounded();
        let shared = Arc::new(Mutex::new(Shared {
            view: View::Hidden,
            entries: Vec::new(),
            revision: 1,
            token: None,
            tx: tx.clone(),
        }));
        let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
        let item = Item { shared: shared.clone(), theme_path: theme_path.clone() };
        let menu = Menu { shared: shared.clone(), theme_path };
        let connection = block_on(async {
            zbus::connection::Builder::session()?
                .name(name.as_str())?
                .serve_at(ITEM_PATH, item)?
                .serve_at(MENU_PATH, menu)?
                .build()
                .await
        })
        .map_err(dbus_error)?;
        listen(&connection, tx.clone()).map_err(dbus_error)?;
        let mut indicator = Indicator {
            connection,
            shared,
            rx,
            tx,
            name,
            mode: Mode::Notification,
            shown: View::Hidden,
            notification: None,
            notification_token: None,
        };
        indicator.mode = indicator.register();
        Ok(indicator)
    }

    pub fn waker(&self) -> Waker {
        Waker(self.tx.clone())
    }

    /// Shows `view`: the item's status, tooltip and menu, or the fallback
    /// notification's change.
    pub fn show(&mut self, view: &View) {
        let previous = std::mem::replace(&mut self.shown, view.clone());
        {
            let mut shared = lock(&self.shared);
            shared.view = view.clone();
            shared.entries = entries(view);
            shared.revision += 1;
        }
        match self.mode {
            Mode::Item => self.signal_item(),
            Mode::Notification => self.notice(&notice_for(&previous, view)),
        }
    }

    /// Tells the user an action failed, in a notification.
    pub fn fail(&mut self, text: &str) {
        let sent = block_on(notify(&self.connection, 0, "Brindle", text, false));
        if let Err(error) = sent {
            log::warn!("can't show a notification ({text}): {error}");
        }
    }

    /// Takes the item off the bus and withdraws the notification: done
    /// explicitly at every exit (`process R16`).
    pub fn close(&mut self) {
        self.notice(&Notice::Close);
        let removed = block_on(async {
            let server = self.connection.object_server();
            server.remove::<Item, _>(ITEM_PATH).await?;
            server.remove::<Menu, _>(MENU_PATH).await?;
            self.connection.release_name(self.name.as_str()).await
        });
        if let Err(error) = removed {
            log::debug!("taking the item off the bus: {error}");
        }
    }

    /// Waits for the next wake or pick, handling the desktop's own changes
    /// on the way. The token is the activation token for a launch.
    pub fn next(&mut self) -> Event {
        loop {
            let Some(inner) = block_on(self.rx.next()) else {
                return Event::Woken;
            };
            match inner {
                Inner::Woken => return Event::Woken,
                Inner::Pick(pick) => {
                    let token = lock(&self.shared).token.take();
                    return Event::Pick { pick, token };
                }
                Inner::Desktop => {
                    let mode = self.register();
                    if mode != self.mode {
                        log::info!("showing the background sessions as {}", mode_name(mode));
                        let shown = self.shown.clone();
                        // Leave the old form's state, then show in the new one.
                        match self.mode {
                            Mode::Notification => self.notice(&Notice::Close),
                            Mode::Item => {}
                        }
                        self.mode = mode;
                        self.shown = View::Hidden;
                        self.show(&shown);
                    }
                }
                Inner::Action { id, action } => {
                    if self.notification == Some(id) && action == "default" {
                        let token = self.notification_token.take();
                        return Event::Pick { pick: Pick::Open, token };
                    }
                }
                Inner::Token { id, token } => {
                    if self.notification == Some(id) {
                        self.notification_token = Some(token);
                    }
                }
                Inner::Closed { id } => {
                    if self.notification == Some(id) {
                        self.notification = None;
                    }
                }
            }
        }
    }

    /// Registers with the watcher, and says which form shows: the item
    /// while a host is registered, else the notification.
    fn register(&self) -> Mode {
        let registered = block_on(async {
            self.connection
                .call_method(Some(WATCHER), WATCHER_PATH, Some(WATCHER), "RegisterStatusNotifierItem", &(self.name.as_str(),))
                .await?;
            let reply = self
                .connection
                .call_method(
                    Some(WATCHER),
                    WATCHER_PATH,
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &(WATCHER, "IsStatusNotifierHostRegistered"),
                )
                .await?;
            let value: OwnedValue = reply.body().deserialize()?;
            zbus::Result::Ok(bool::try_from(value).unwrap_or(false))
        });
        match registered {
            Ok(true) => Mode::Item,
            Ok(false) => Mode::Notification,
            Err(error) => {
                log::info!("no StatusNotifierItem watcher ({error}): using notifications");
                Mode::Notification
            }
        }
    }

    /// Says the item's status, tooltip and menu changed.
    fn signal_item(&self) {
        let revision = lock(&self.shared).revision;
        let emitted = block_on(async {
            let server = self.connection.object_server();
            let item = server.interface::<_, Item>(ITEM_PATH).await?;
            let emitter = item.signal_emitter();
            Item::new_status(emitter, status(&self.shown)).await?;
            Item::new_tool_tip(emitter).await?;
            Item::new_icon(emitter).await?;
            Item::new_attention_icon(emitter).await?;
            let menu = server.interface::<_, Menu>(MENU_PATH).await?;
            Menu::layout_updated(menu.signal_emitter(), revision, 0).await
        });
        if let Err(error) = emitted {
            log::warn!("updating the tray item: {error}");
        }
    }

    /// Sends, replaces or withdraws the fallback notification.
    fn notice(&mut self, notice: &Notice) {
        match notice {
            Notice::Nothing => {}
            Notice::Send { summary, body } => {
                match block_on(notify(&self.connection, self.notification.unwrap_or(0), summary, body, true)) {
                    Ok(id) => self.notification = Some(id),
                    Err(error) => log::warn!("can't show the background sessions' notification: {error}"),
                }
            }
            Notice::Close => {
                if let Some(id) = self.notification.take() {
                    let closed = block_on(self.connection.call_method(
                        Some(NOTIFICATIONS),
                        NOTIFICATIONS_PATH,
                        Some(NOTIFICATIONS),
                        "CloseNotification",
                        &(id,),
                    ));
                    if let Err(error) = closed {
                        log::debug!("closing notification {id}: {error}");
                    }
                }
            }
        }
    }
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Item => "a StatusNotifierItem",
        Mode::Notification => "a notification",
    }
}

fn dbus_error(error: zbus::Error) -> io::Error {
    io::Error::other(format!("session bus: {error}"))
}

/// The item's `Status`.
fn status(view: &View) -> &'static str {
    match view {
        View::Hidden => "Passive",
        View::Shown(_) if view.attention() => "NeedsAttention",
        View::Shown(_) => "Active",
    }
}

/// Sends a notification (replacing `replaces` when not 0), with a default
/// action that opens Brindle when `opens` says so.
async fn notify(connection: &Connection, replaces: u32, summary: &str, body: &str, opens: bool) -> zbus::Result<u32> {
    let actions: Vec<&str> = if opens { vec!["default", "Open Brindle"] } else { Vec::new() };
    let mut hints: HashMap<&str, Value> = HashMap::new();
    hints.insert("desktop-entry", Value::from("brindle"));
    let reply = connection
        .call_method(
            Some(NOTIFICATIONS),
            NOTIFICATIONS_PATH,
            Some(NOTIFICATIONS),
            "Notify",
            &("Brindle", replaces, "brindle", summary, body, actions, hints, -1i32),
        )
        .await?;
    reply.body().deserialize::<u32>()
}

/// Forwards the bus's signals the indicator follows: the watcher's owner
/// and host registrations, and the notification server's signals.
fn listen(connection: &Connection, tx: UnboundedSender<Inner>) -> zbus::Result<()> {
    let rules = [
        MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?
            .add_arg(WATCHER)?
            .build(),
        MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(WATCHER)?.build(),
        MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(NOTIFICATIONS)?.path(NOTIFICATIONS_PATH)?.build(),
    ];
    for rule in rules {
        let stream = block_on(MessageStream::for_match_rule(rule, connection, None))?;
        let tx = tx.clone();
        std::thread::Builder::new()
            .name("tray-dbus-signals".into())
            .spawn(move || block_on(forward(stream, tx)))
            .map_err(|error| zbus::Error::Failure(error.to_string()))?;
    }
    Ok(())
}

async fn forward(mut stream: MessageStream, tx: UnboundedSender<Inner>) {
    while let Some(message) = stream.next().await {
        let Ok(message) = message else { continue };
        let header = message.header();
        let member = header.member().map(|member| member.as_str().to_string()).unwrap_or_default();
        let inner = match member.as_str() {
            "NameOwnerChanged" | "StatusNotifierHostRegistered" | "StatusNotifierHostUnregistered" => Some(Inner::Desktop),
            "ActionInvoked" => message.body().deserialize::<(u32, String)>().ok().map(|(id, action)| Inner::Action { id, action }),
            "ActivationToken" => message.body().deserialize::<(u32, String)>().ok().map(|(id, token)| Inner::Token { id, token }),
            "NotificationClosed" => message.body().deserialize::<(u32, u32)>().ok().map(|(id, _)| Inner::Closed { id }),
            _ => None,
        };
        if let Some(inner) = inner
            && tx.unbounded_send(inner).is_err()
        {
            break;
        }
    }
}

/// Writes the glyphs where `IconThemePath` finds them, both directly and
/// as a theme's symbolic icons, and returns the path, or none when they
/// couldn't be written (the panel then looks in the icon theme alone).
fn write_icons(dir: &Path) -> Option<PathBuf> {
    let symbolic = dir.join("hicolor").join("symbolic").join("apps");
    let written = std::fs::create_dir_all(&symbolic).and_then(|()| {
        for place in [dir, symbolic.as_path()] {
            for (name, glyph) in GLYPHS {
                std::fs::write(place.join(format!("{name}.svg")), glyph)?;
            }
        }
        Ok(())
    });
    match written {
        Ok(()) => Some(dir.to_path_buf()),
        Err(error) => {
            log::warn!("can't write the tray's icons in {}: {error}", dir.display());
            None
        }
    }
}

/// The dbusmenu entries for `view`: the root (0), then the rows in order,
/// the destructive one's confirming item as its child.
fn entries(view: &View) -> Vec<Entry> {
    let mut entries = vec![Entry { id: 0, parent: -1, properties: vec![("children-display", Prop::Text("submenu".into()))], pick: None }];
    let View::Shown(shown) = view else {
        return entries;
    };
    let label = |text: &str| ("label", Prop::Text(menu_text(text, Mnemonic::Underscore)));
    for row in shown.rows() {
        let id = i32::try_from(entries.len()).unwrap_or(i32::MAX);
        match &row {
            Row::Header(text) => entries.push(Entry { id, parent: 0, properties: vec![label(text), ("enabled", Prop::Flag(false))], pick: None }),
            Row::Separator => entries.push(Entry { id, parent: 0, properties: vec![("type", Prop::Text("separator".into()))], pick: None }),
            Row::Open => entries.push(Entry { id, parent: 0, properties: vec![label(&row.label())], pick: Some(Pick::Open) }),
            Row::More(_) => entries.push(Entry { id, parent: 0, properties: vec![label(&row.label())], pick: Some(Pick::More) }),
            Row::Session(item) => entries.push(Entry {
                id,
                parent: 0,
                properties: vec![label(&item.label)],
                pick: Some(Pick::Session { id: item.id, key: item.key.clone() }),
            }),
            Row::End(end) => {
                entries.push(Entry {
                    id,
                    parent: 0,
                    properties: vec![label(&end.label()), ("children-display", Prop::Text("submenu".into()))],
                    pick: None,
                });
                entries.push(Entry { id: id + 1, parent: id, properties: vec![label(&confirm(end))], pick: Some(Pick::ConfirmEnd) });
            }
        }
    }
    entries
}

fn confirm(end: &End) -> String {
    end.confirm_label()
}

/// An entry's properties, those named in `names` only when it names any.
fn properties(entry: &Entry, names: &[String]) -> HashMap<String, OwnedValue> {
    entry
        .properties
        .iter()
        .filter(|(name, _)| names.is_empty() || names.iter().any(|wanted| wanted == name))
        .filter_map(|(name, prop)| {
            let value = match prop {
                Prop::Text(text) => Value::from(text.clone()),
                Prop::Flag(flag) => Value::from(*flag),
            };
            OwnedValue::try_from(value).ok().map(|value| (name.to_string(), value))
        })
        .collect()
}

/// The layout under `parent`, `depth` levels deep (-1: all).
/// A dbusmenu layout node, `(ia{sv}av)`: its id, properties and children.
type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

/// A StatusNotifierItem tooltip, `(sa(iiay)ss)`: an icon name, pixmaps,
/// a title and a description.
type ToolTip = (String, Vec<(i32, i32, Vec<u8>)>, String, String);

fn layout(entries: &[Entry], parent: i32, depth: i32, names: &[String]) -> Layout {
    let properties = entries.iter().find(|entry| entry.id == parent).map(|entry| properties(entry, names)).unwrap_or_default();
    let children = if depth == 0 {
        Vec::new()
    } else {
        entries
            .iter()
            .filter(|entry| entry.parent == parent)
            .filter_map(|entry| {
                let (id, props, children) = layout(entries, entry.id, depth - 1, names);
                let structure = StructureBuilder::new().add_field(id).add_field(props).add_field(children).build().ok()?;
                OwnedValue::try_from(Value::Structure(structure)).ok()
            })
            .collect()
    };
    (parent, properties, children)
}

/// `org.kde.StatusNotifierItem`.
struct Item {
    shared: Arc<Mutex<Shared>>,
    theme_path: Option<PathBuf>,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "brindle"
    }

    #[zbus(property)]
    fn title(&self) -> &str {
        "Brindle"
    }

    #[zbus(property)]
    fn status(&self) -> String {
        status(&lock(&self.shared).view).to_string()
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        ICON_NAME
    }

    #[zbus(property)]
    fn attention_icon_name(&self) -> &str {
        ATTENTION_ICON_NAME
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> String {
        self.theme_path.as_ref().map(|path| path.display().to_string()).unwrap_or_default()
    }

    #[zbus(property)]
    fn tool_tip(&self) -> ToolTip {
        let tooltip = lock(&self.shared).view.tooltip().unwrap_or_default();
        (ICON_NAME.to_string(), Vec::new(), "Brindle".to_string(), tooltip)
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(MENU_PATH).unwrap_or_default()
    }

    fn activate(&self, _x: i32, _y: i32) {
        let shared = lock(&self.shared);
        shared.tx.unbounded_send(Inner::Pick(Pick::Open)).ok();
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {}

    fn context_menu(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: &str) {}

    /// The host's activation token for the `Activate` that follows, which
    /// the launched Brindle raises its window with on Wayland.
    fn provide_xdg_activation_token(&self, token: String) {
        lock(&self.shared).token = Some(token);
    }

    #[zbus(signal)]
    async fn new_status(emitter: &SignalEmitter<'_>, status: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_attention_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// `com.canonical.dbusmenu`.
struct Menu {
    shared: Arc<Mutex<Shared>>,
    theme_path: Option<PathBuf>,
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        self.theme_path.iter().map(|path| path.display().to_string()).collect()
    }

    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> (u32, Layout) {
        let shared = lock(&self.shared);
        (shared.revision, layout(&shared.entries, parent_id, recursion_depth, &property_names))
    }

    fn get_group_properties(&self, ids: Vec<i32>, property_names: Vec<String>) -> Vec<(i32, HashMap<String, OwnedValue>)> {
        let shared = lock(&self.shared);
        shared
            .entries
            .iter()
            .filter(|entry| ids.is_empty() || ids.contains(&entry.id))
            .map(|entry| (entry.id, properties(entry, &property_names)))
            .collect()
    }

    fn get_property(&self, id: i32, name: String) -> zbus::fdo::Result<OwnedValue> {
        let shared = lock(&self.shared);
        let entry = shared.entries.iter().find(|entry| entry.id == id).ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("no item {id}")))?;
        properties(entry, std::slice::from_ref(&name))
            .remove(&name)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("item {id} has no {name}")))
    }

    fn event(&self, id: i32, event_id: String, _data: OwnedValue, _timestamp: u32) {
        self.clicked(id, &event_id);
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        for (id, event_id, _, _) in &events {
            self.clicked(*id, event_id);
        }
        Vec::new()
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }

    #[zbus(signal)]
    async fn layout_updated(emitter: &SignalEmitter<'_>, revision: u32, parent: i32) -> zbus::Result<()>;
}

impl Menu {
    fn clicked(&self, id: i32, event_id: &str) {
        if event_id != "clicked" {
            return;
        }
        let shared = lock(&self.shared);
        if let Some(pick) = shared.entries.iter().find(|entry| entry.id == id).and_then(|entry| entry.pick.clone()) {
            shared.tx.unbounded_send(Inner::Pick(pick)).ok();
        }
    }
}

/// Starts the tray for this machine's server: `exe --tray --app APP` in a
/// systemd scope of its own (`brindle-tray-…`, unless `BRINDLE_NO_SCOPE`),
/// waiting only for the first process, which forks the tray away and exits.
pub fn start_detached(exe: &Path, app: &Path) -> io::Result<()> {
    let decision = scope::current();
    let args: Vec<OsString> = vec!["--tray".into(), "--app".into(), app.as_os_str().to_owned()];
    // `/proc/<pid>/exe`, which still names this binary after an install
    // replaced it (`scope::command`).
    let program = match &decision {
        scope::Decision::Scope(_) => PathBuf::from(format!("/proc/{}/exe", std::process::id())),
        scope::Decision::Plain(_) => exe.to_path_buf(),
    };
    let mut command = scope::command(&decision, &scope::new_unit_name("tray"), program.as_os_str(), &args);
    command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let status = command.status()?;
    if status.success() { Ok(()) } else { Err(io::Error::other(format!("the tray's start exited ({status})"))) }
}

/// The Windows launch step (`--tray-launch`), which this platform has none of.
pub fn launch_step(_exe: &Path, _app: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "--tray-launch is for Windows"))
}

/// Detaches the tray from its starter: a fork whose parent exits, a new
/// session, a second fork, then standard input and output on `/dev/null`
/// and standard error on `log`. Called before any thread starts.
pub fn daemonize(log: &std::fs::File) -> io::Result<()> {
    // SAFETY: single-threaded here (before the tray starts any thread), so
    // forking is sound; the parents exit at once with `_exit`.
    unsafe {
        match libc::fork() {
            -1 => return Err(io::Error::last_os_error()),
            0 => {}
            _ => libc::_exit(0),
        }
        if libc::setsid() == -1 {
            return Err(io::Error::last_os_error());
        }
        match libc::fork() {
            -1 => return Err(io::Error::last_os_error()),
            0 => {}
            _ => libc::_exit(0),
        }
    }
    let null = std::fs::OpenOptions::new().read(true).write(true).open("/dev/null")?;
    for (from, to) in [(null.as_raw_fd(), 0), (null.as_raw_fd(), 1), (log.as_raw_fd(), 2)] {
        // SAFETY: both are open fds.
        if unsafe { libc::dup2(from, to) } == -1 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Starts Brindle (`app args`) for a pick, outside the tray's scope, with
/// the host's activation token so its window takes focus on Wayland. The
/// tray reaps it on a thread of its own.
pub fn launch(app: &Path, args: &[String], token: Option<&str>) -> io::Result<()> {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let mut command = scope::command(&scope::current(), &scope::new_unit_name("app"), app.as_os_str(), &args);
    command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    command.env_remove("XDG_ACTIVATION_TOKEN").env_remove("DESKTOP_STARTUP_ID");
    if let Some(token) = token {
        command.env("XDG_ACTIVATION_TOKEN", token);
    }
    let mut child = command.spawn()?;
    std::thread::Builder::new().name("tray-launched".into()).spawn(move || child.wait())?;
    Ok(())
}

/// Whether this process is an elevated one, which has no indicator: never
/// on Linux.
pub fn elevated() -> bool {
    false
}
