//! The conversations palette (OpenSpec change `agents-session-list`): what
//! the window knows of its zones for the conversations plans, the palette's
//! lister and pages, and where a chosen conversation opens; and the agent
//! options palette a zone opens the same way (`open_agent_options`).

use std::path::{Path, PathBuf};

use gpui::{App, AppContext as _, Context, Entity, SharedString, Subscription, Window};

use crate::actions::*;
use crate::agent::conversations::{
    self as conversations, ArchivePlan, ConversationsModel, ListedIn, Listed, Lister, Open, Pane, Place, RowAction, RowMenu,
    Scope, ZoneAt, ZoneFacts, archive_plan, archived_notice, list_dir, lister_plan, open_mark, open_plan, unarchived_notice,
};
use crate::agent::model::{ListFor, ListerState};
use crate::agent::commands::{self, OptionPick};
use crate::agent::{Agent, AgentListed, AgentTidied};
use brindle_ui::{ItemKey, ItemMenuVia, MenuEntry, MenuItem};
use crate::agent::spawn::{ChoosingDir, OpenedBy};
use crate::config::{Profile, ProfileKey, ProfileKind};
use crate::ids::TabId;
use crate::palette_rows::PaletteGroup;
use crate::picker::Palette;
use crate::server::Host;
use crate::server::homes::home_of;
use crate::zone_view::{NewAgent, SplitAxis, ZoneSpec, ZoneStart, ZoneTreeView};

use super::directory::{DirThen, record_dir};
use super::launch::{ListStart, list_start};
use super::overlays::{OverlayKind, PaletteRole};
use super::tabs::Pick;
use super::{Overlay, PaletteKind, Workspace, profile_rows, unix_now};

/// The conversations palette (OpenSpec change `agents-session-list`
/// decisions 3 to 5): its model, `profile`'s conversations on `host` in
/// `dir`, asked from the pane `from`, listed through `lister`.
pub(super) struct ConversationsPalette {
    pub(super) model: ConversationsModel,
    profile: Profile,
    host: Host,
    /// The directory listed, as picked, typed or written: a `Chosen` one
    /// (the directory palette's) is recorded as recent once a conversation
    /// opens from the list (OpenSpec change `agents-resume-asks-directory`,
    /// decision 3).
    dir: ChoosingDir,
    from: ZoneAt,
    lister: Entity<Agent>,
    /// The agent started for the list (`lister` itself), which the palette
    /// holds until a choice takes it: closing the palette ends it.
    chooser: Option<Entity<Agent>>,
    /// Whether the first page was asked for.
    asked: bool,
    /// The row menu last opened (G24, OpenSpec change
    /// `agents-air-session-management`), which a choice in the window's
    /// context menu acts on.
    row_menu: Option<RowMenu>,
    /// The archive, unarchive or rename sent through the lister, waiting
    /// for its answer.
    tidying: Option<Tidying>,
    _subscriptions: Vec<Subscription>,
}

/// The directory a conversation `lister` listed is continued in: in full, as
/// far as it is known ([`Agent::full_dir`]), since ACP ties a conversation to
/// its directory's full path and the core sends on the one it is given
/// (OpenSpec change `agents-remote-home-paths`, decision 4); else `dir`, the
/// palette's, as it was written.
fn listed_in(lister: &Entity<Agent>, dir: Option<PathBuf>, cx: &App) -> Option<PathBuf> {
    lister.read(cx).full_dir(cx).map(PathBuf::from).or(dir)
}

/// What an archive, unarchive or rename the palette sent was for, which
/// its answer finishes (decision 11).
enum Tidying {
    /// The row menu's Archive: the notice says where it went.
    Archive(Listed),
    /// The row menu's Unarchive: the notice says so.
    Unarchive(Listed),
    /// An archived conversation chosen: unarchived, then opened.
    Open(Listed),
    /// The row menu's Rename….
    Rename,
}

impl ConversationsPalette {
    pub(super) fn profile_name(&self) -> String {
        self.profile.name.clone()
    }

    pub(super) fn host(&self) -> &Host {
        &self.host
    }

    /// The directory listed, as written.
    fn listed_dir(&self) -> Option<&Path> {
        self.dir.dir()
    }

    /// Records the directory the person chose for this list as recent, now
    /// that a conversation opens from it.
    fn record_chosen(&self, cx: &mut App) {
        record_chosen(&self.dir, &self.host, cx);
    }

    /// Ends the agent started for the list, which no choice took.
    pub(super) fn close_chooser(&mut self, cx: &mut App) {
        if let Some(chooser) = self.chooser.take() {
            chooser.update(cx, |agent, _| agent.close());
        }
    }
}

/// Records `dir` as `host`'s recent directory when a person chose it for
/// a list (decision 3): nothing for one asked for.
fn record_chosen(dir: &ChoosingDir, host: &Host, cx: &mut App) {
    if let ChoosingDir::Chosen(dir) = dir {
        record_dir(host, dir, cx);
    }
}

/// The window's context menu entries for row menu `menu`: each item keyed
/// by its label, an Archive that can't act disabled with why.
fn row_menu_entries(menu: &RowMenu) -> Vec<MenuEntry> {
    menu.items
        .iter()
        .map(|item| {
            let entry = MenuItem::new(item.action.label()).key(item.action.label()).disabled(item.refused.is_some());
            match item.refused {
                Some(why) => entry.description(why).into(),
                None => entry.into(),
            }
        })
        .collect()
}

impl Workspace {
    /// What the conversations plans know of every zone of the window, the
    /// active tab's the most recent.
    pub(super) fn conversation_facts(&self, cx: &App) -> Vec<ZoneFacts> {
        let active = self.active_tab().map(|tab| tab.id);
        self.tabs
            .iter()
            .flat_map(|tab| {
                let base = if Some(tab.id) == active { 1 << 32 } else { 0 };
                tab.zones().map(|zones| zones.read(cx).zone_facts(tab.id, base, cx)).unwrap_or_default()
            })
            .collect()
    }

    /// The active tab's active zone.
    fn active_zone_at(&self, cx: &App) -> Option<ZoneAt> {
        let tab = self.active_tab()?;
        Some(ZoneAt { tab: tab.id, zone: tab.zones()?.read(cx).active_id() })
    }

    pub(super) fn tab_zones(&self, tab: TabId) -> Option<Entity<ZoneTreeView>> {
        self.tabs.iter().find(|t| t.id == tab).and_then(|t| t.zones().cloned())
    }

    /// An agent zone's options palette (OpenSpec change `agents-commands`,
    /// flag 7): every option of zone `from`'s session, or option
    /// `option`'s choices; the choice goes back to the zone, which sends
    /// the set. Nothing when there is nothing to list.
    pub(super) fn open_agent_options(&mut self, from: ZoneAt, option: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.tab_zones(from.tab).and_then(|zones| zones.read(cx).agent_of(from.zone, cx)) else {
            return;
        };
        let Some(list) = commands::options_palette(agent.read(cx).model().options(), option) else { return };
        let palette = cx.new(|cx| Palette::list_grouped(list.groups, list.title, None, cx));
        self.show_palette(palette, PaletteKind::AgentOptions { from, picks: list.picks }, window, cx);
    }

    /// A row of the options palette was chosen: a select's choices listed,
    /// or the set sent through the zone.
    pub(super) fn agent_options_confirmed(&mut self, from: ZoneAt, pick: Option<OptionPick>, window: &mut Window, cx: &mut Context<Self>) {
        match pick {
            Some(OptionPick::Open { option }) => self.open_agent_options(from, Some(&option), window, cx),
            Some(OptionPick::Set { option, name, value }) => {
                self.dismiss_overlay(window, cx);
                if let Some(agent) = self.tab_zones(from.tab).and_then(|zones| zones.read(cx).agent_of(from.zone, cx)) {
                    agent.update(cx, |agent, cx| agent.set_option(&option, name, value, cx));
                }
            }
            Some(OptionPick::Keep) => self.dismiss_overlay(window, cx),
            None => {}
        }
    }

    /// An agent zone's Conversations… (and `agent_conversations`, and a
    /// `-r` launch): the palette for its own profile, from it.
    pub(super) fn open_zone_conversations(&mut self, from: ZoneAt, window: &mut Window, cx: &mut Context<Self>) {
        let Some(zones) = self.tab_zones(from.tab) else { return };
        let Some(zone) = zones.read(cx).zone(from.zone) else { return };
        let config = Self::settings(cx);
        // The config's profile of that name, else the zone's as last seen.
        let profile = config
            .profile_index(&zone.profile.name)
            .map_or_else(|| zone.profile.clone(), |ix| config.profiles[ix].clone());
        // The zone has a directory already: it never asks (OpenSpec change
        // `agents-resume-asks-directory`, decision 1).
        let Some((host, dir)) = self.list_target(&profile, from, cx) else { return };
        self.list_conversations(profile, host, ChoosingDir::Asked(dir), from, window, cx);
    }

    /// `agent_continue_conversation`: the conversations palette for the
    /// config's agent profile, asking which first when it has several (the
    /// active zone's first when it is one), from the active zone.
    pub(super) fn continue_agent_conversation(&mut self, _: &AgentContinueConversation, window: &mut Window, cx: &mut Context<Self>) {
        if !self.toggles_open(OverlayKind::Palette(PaletteRole::Conversations), window, cx) {
            return;
        }
        let Some(from) = self.active_zone_at(cx) else { return };
        let config = Self::settings(cx);
        let names = config.profiles.iter().map(|p| p.name.as_str());
        let agents: Vec<ProfileKey> = (0..config.profiles.len())
            .filter(|&ix| config.profiles[ix].kind() == ProfileKind::Agent)
            .filter_map(|ix| ProfileKey::of(names.clone(), ix))
            .collect();
        let active = self
            .tab_zones(from.tab)
            .and_then(|zones| zones.read(cx).zone(from.zone).map(|zone| zone.profile.name.clone()))
            .and_then(|name| config.profile_index(&name))
            .and_then(|ix| ProfileKey::of(names.clone(), ix));
        let keys = conversations::ask_order(agents, active.as_ref());
        let profiles: Vec<Profile> =
            keys.iter().filter_map(|key| config.find_profile(key).map(|ix| config.profiles[ix].clone())).collect();
        match profiles.as_slice() {
            [] => {}
            [profile] => {
                let profile = profile.clone();
                self.open_conversations(profile, from, window, cx);
            }
            [..] => {
                let rows = profile_rows(&profiles, &[]);
                let palette = cx.new(|cx| Palette::list(rows, "Continue a conversation of…", cx));
                self.show_palette(palette, PaletteKind::ConversationsProfile { keys, from }, window, cx);
            }
        }
    }

    /// Lists `profile`'s conversations from the pane `from`, which asks for
    /// its directory first when a new tab of the profile would
    /// ([`list_start`], OpenSpec change `agents-resume-asks-directory`,
    /// decision 1): the directory palette, whose choice lists
    /// ([`DirThen::List`]); otherwise at once.
    pub(super) fn open_conversations(&mut self, profile: Profile, from: ZoneAt, window: &mut Window, cx: &mut Context<Self>) {
        let Some(listed) = self.list_target(&profile, from, cx) else { return };
        match list_start(&profile, listed) {
            ListStart::Ask { host } => {
                let active = self.active_cwd_for(&host, cx);
                self.ask_directory(profile, host, DirThen::List { from }, active, window, cx);
            }
            ListStart::In { host, dir } => self.list_conversations(profile, host, ChoosingDir::Asked(dir), from, window, cx),
        }
    }

    /// The host and directory a list of `profile`'s conversations from the
    /// pane `from` is for ([`list_dir`]): where a new zone of the profile
    /// split from the pane would run and start. The notice line says why
    /// when the profile's remote can't be used, and there is none.
    fn list_target(&mut self, profile: &Profile, from: ZoneAt, cx: &mut Context<Self>) -> Option<(Host, Option<PathBuf>)> {
        let zones = self.tab_zones(from.tab)?;
        let config = Self::settings(cx).clone();
        let listed = {
            let zones = zones.read(cx);
            let zone = zones.zone(from.zone)?;
            let pane_dir = zones.zone_working_directory(from.zone, cx);
            let pane = Pane { profile: &zone.profile, host: zone.inherited_host(cx), dir: pane_dir.as_deref() };
            list_dir(&config, pane, profile, dirs::home_dir().as_deref(), crate::terminal::process::LOCAL_PATH_STYLE)
        };
        match listed {
            Ok(listed) => Some(listed),
            // The profile's remote can't be used: no conversations to list
            // from it, and the notice says why.
            Err(problem) => {
                self.show_notice(problem.to_string(), cx);
                None
            }
        }
    }

    /// Opens the conversations palette for `profile` on `host` in `dir`
    /// from the pane `from` (decisions 3 and 4): listed through a ready zone
    /// of the profile there or an agent started choosing for it, in the
    /// directory a person chose when `dir` says so.
    pub(super) fn list_conversations(
        &mut self,
        profile: Profile,
        host: Host,
        dir: ChoosingDir,
        from: ZoneAt,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        super::directory::learn_home(&host, cx);
        let home = home_of(&host, cx);
        let facts = self.conversation_facts(cx);
        let local = crate::terminal::process::LOCAL_PATH_STYLE;
        let (lister, chooser) = match lister_plan(&profile.name, &host, dir.dir(), from, &facts, home.as_deref(), local) {
            Lister::Zone(at) => {
                let Some(agent) = self.tab_zones(at.tab).and_then(|zones| zones.read(cx).agent_of(at.zone, cx)) else {
                    return;
                };
                (agent, None)
            }
            Lister::Chooser => {
                let remembered = crate::session::AgentOptionsStore::starting(&profile, cx);
                let (profile, host, cwd) = (profile.clone(), host.clone(), dir.clone());
                let opened = OpenedBy::Window;
                let request = NewAgent::Choosing { profile, host, cwd, opened, first: None, launch: None, remembered };
                let agent = self.starts.agent(request, cx);
                (agent.clone(), Some(agent))
            }
        };
        let mut model =
            ConversationsModel::new(profile.name.clone(), Agent::dir_shown(&host, dir.dir(), cx), chooser.is_some());
        model.set_open(
            facts
                .iter()
                .filter_map(|zone| zone.conversation.clone())
                .filter(|id| open_mark(id, &profile.name, &host, &facts))
                .collect(),
        );
        let subscriptions = vec![
            cx.observe_in(&lister, window, |this, _, _, cx| this.conversations_lister_changed(cx)),
            cx.subscribe(&lister, |this, _, AgentListed(outcome): &AgentListed, cx| {
                this.conversations_listed(outcome.clone(), cx);
            }),
            cx.subscribe_in(&lister, window, |this, _, tidied: &AgentTidied, window, cx| {
                this.conversations_tidied(tidied.clone(), window, cx);
            }),
        ];
        let title = model.title();
        let empty = model.empty_text().map(SharedString::from);
        let palette = cx.new(|cx| {
            Palette::list_grouped(vec![PaletteGroup::unnamed(Vec::new())], title, empty, cx).with_row_menus(cx)
        });
        let state = ConversationsPalette {
            model,
            profile,
            host,
            dir,
            from,
            lister: lister.clone(),
            chooser,
            asked: false,
            row_menu: None,
            tidying: None,
            _subscriptions: subscriptions,
        };
        self.show_palette(palette, PaletteKind::Conversations(Box::new(state)), window, cx);
        // A ready zone lists at once; a chooser once it is choosing.
        self.conversations_lister_changed(cx);
    }

    /// The open conversations palette, if that is what shows.
    pub(super) fn conversations_palette(&mut self) -> Option<&mut ConversationsPalette> {
        match &mut self.overlay {
            Overlay::Palette { kind: PaletteKind::Conversations(palette), .. } => Some(palette),
            Overlay::Closed
            | Overlay::SessionsOpening(_)
            | Overlay::Palette { .. }
            | Overlay::ProfileMenu
            | Overlay::ContextMenu { .. }
            | Overlay::CloseConfirm { .. }
            | Overlay::LinkConfirm { .. }
            | Overlay::RuleEditor => None,
        }
    }

    /// A host said its home directory (OpenSpec change
    /// `agents-remote-home-paths`): an open conversations palette on it
    /// names its directory from home.
    pub(super) fn conversations_home_learned(&mut self, cx: &mut Context<Self>) {
        let Some(palette) = self.conversations_palette() else { return };
        palette.model.set_dir(Agent::dir_shown(&palette.host, palette.dir.dir(), cx));
        let title = palette.model.title();
        if let Some(view) = self.palette.view().cloned() {
            view.update(cx, |view, cx| view.set_title(title, cx));
        }
        self.show_conversations(true, cx);
    }

    /// The lister's agent changed: once it can list, the first page is
    /// asked for; one that can't says why in the palette.
    fn conversations_lister_changed(&mut self, cx: &mut Context<Self>) {
        let Some(palette) = self.conversations_palette() else { return };
        let lister = palette.lister.clone();
        match palette.model.state() {
            conversations::ListState::Starting | conversations::ListState::Listing => {}
            conversations::ListState::Listed | conversations::ListState::Failed(_) => return,
        }
        match lister.read(cx).lister_state() {
            ListerState::Starting => return,
            ListerState::Lists if !palette.asked => {
                palette.model.listing();
                palette.asked = true;
                lister.update(cx, |agent, cx| agent.list(None, ListFor::Palette, cx));
            }
            ListerState::Lists => return,
            ListerState::Failed(why) => palette.model.failed(why),
        }
        self.show_conversations(false, cx);
    }

    /// A list the palette asked for was answered.
    fn conversations_listed(&mut self, outcome: Result<conversations::Page, String>, cx: &mut Context<Self>) {
        let Some(palette) = self.conversations_palette() else { return };
        match outcome {
            Ok(page) => palette.model.page(page),
            Err(why) => palette.model.failed(why),
        }
        self.show_conversations(true, cx);
    }

    /// Shows the conversations palette's model, keeping the highlighted row
    /// when `keep` (a page appended below it).
    pub(super) fn show_conversations(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some(view) = self.palette.view().cloned() else { return };
        let Some(palette) = self.conversations_palette() else { return };
        let rows = palette.model.rows(unix_now() as i64);
        let empty = palette.model.empty_text().map(SharedString::from);
        let keep = if keep { view.read(cx).highlighted(cx) } else { None };
        view.update(cx, |view, cx| view.set_groups(vec![PaletteGroup::unnamed(rows)], empty, keep, cx));
        cx.notify();
    }

    /// Takes the conversations palette out of the overlay, so closing the
    /// palette leaves its chooser to whoever takes it.
    fn take_conversations(&mut self) -> Option<Box<ConversationsPalette>> {
        self.conversations_palette()?;
        match std::mem::replace(&mut self.overlay, Overlay::Closed) {
            Overlay::Palette { kind: PaletteKind::Conversations(palette), .. } => Some(palette),
            Overlay::Closed
            | Overlay::SessionsOpening(_)
            | Overlay::Palette { .. }
            | Overlay::ProfileMenu
            | Overlay::ContextMenu { .. }
            | Overlay::CloseConfirm { .. }
            | Overlay::LinkConfirm { .. }
            | Overlay::RuleEditor => None,
        }
    }

    /// Ends the agent the open conversations palette started, which no
    /// choice took (decision 3: escape, another overlay, the window closing,
    /// a quit).
    pub(super) fn close_palette_chooser(&mut self, cx: &mut Context<Self>) {
        if let Some(chooser) = self.conversations_palette().and_then(|palette| palette.chooser.take()) {
            chooser.update(cx, |agent, _| agent.close());
        }
        self.close_rename_chooser(cx);
    }

    /// Confirming row `ix` of the conversations palette.
    pub(super) fn conversations_confirmed(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(palette) = self.conversations_palette() else { return };
        match palette.model.confirm(ix) {
            conversations::Pick::Nothing => {}
            conversations::Pick::More(cursor) => {
                let (lister, archived) = (palette.lister.clone(), palette.model.scope() == Scope::Archived);
                lister.update(cx, |agent, cx| agent.list_scoped(Some(cursor), archived, ListFor::Palette, cx));
                self.show_conversations(true, cx);
            }
            conversations::Pick::Conversation(listed) => self.open_listed(listed, window, cx),
            conversations::Pick::Place(listed, place) => self.open_placed(listed.id, place, window, cx),
            // The archived stage (`agents-air-session-management`,
            // decision 11), which the model shows listing.
            conversations::Pick::Archived => self.conversations_relisted(window, cx),
            // An archived conversation: unarchived first, then opened once
            // the agent says so.
            conversations::Pick::Unarchive(listed) => {
                let lister = palette.lister.clone();
                palette.tidying = Some(Tidying::Open(listed.clone()));
                lister.update(cx, |agent, cx| agent.archive_listed(&listed.id, false, cx));
            }
        }
    }

    /// Opens chosen conversation `listed` (decision 5): the zone that
    /// shows it, the pane it was asked from, or the question of where.
    fn open_listed(&mut self, listed: Listed, window: &mut Window, cx: &mut Context<Self>) {
        let Some(palette) = self.conversations_palette() else { return };
        let (profile, host, from) = (palette.profile.name.clone(), palette.host.clone(), palette.from);
        let dir = palette.listed_dir().map(Path::to_path_buf);
        let facts = self.conversation_facts(cx);
        let home = home_of(&host, cx);
        let style = host.path_style(crate::terminal::process::LOCAL_PATH_STYLE);
        let listed_in = ListedIn { dir: dir.as_deref(), home: home.as_deref(), style };
        match open_plan(&listed.id, &profile, &host, from, &facts, listed_in) {
            Open::Show(at) => {
                self.dismiss_overlay(window, cx);
                self.show_zone(at, window, cx);
            }
            Open::Here(at) => self.open_here(at, listed.id, window, cx),
            Open::Ask => {
                let splits = self.tab_zones(from.tab).is_some_and(|zones| {
                    let zones = zones.read(cx);
                    zones.can_split(from.zone, SplitAxis::Horizontal, window, cx)
                        || zones.can_split(from.zone, SplitAxis::Vertical, window, cx)
                });
                let Some(palette) = self.conversations_palette() else { return };
                palette.model.ask(listed, splits);
                self.clear_palette_filter(window, cx);
                self.show_conversations(false, cx);
            }
        }
    }

    /// The palette's list was asked for again from its first page in
    /// another scope (the archived stage, or back to the active list): its
    /// title follows, its filter empties, and the lister lists.
    pub(super) fn conversations_relisted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(palette) = self.conversations_palette() else { return };
        let (lister, title, archived) =
            (palette.lister.clone(), palette.model.title(), palette.model.scope() == Scope::Archived);
        lister.update(cx, |agent, cx| agent.list_scoped(None, archived, ListFor::Palette, cx));
        if let Some(view) = self.palette.view().cloned() {
            view.update(cx, |view, cx| view.set_title(title, cx));
        }
        self.clear_palette_filter(window, cx);
        self.show_conversations(false, cx);
    }

    /// The list again in the scope it shows, after a row's rename, archive
    /// or unarchive.
    pub(super) fn conversations_list_again(&mut self, cx: &mut Context<Self>) {
        let Some(palette) = self.conversations_palette() else { return };
        palette.model.list_again();
        let (lister, archived) = (palette.lister.clone(), palette.model.scope() == Scope::Archived);
        lister.update(cx, |agent, cx| agent.list_scoped(None, archived, ListFor::Palette, cx));
        self.show_conversations(false, cx);
    }

    /// A right press or shift-F10 on row `row` of the open palette (G24):
    /// the conversations palette's row menu, in the window's context menu
    /// with the palette left open, when the row has one.
    pub(super) fn open_row_menu(&mut self, row: usize, via: &ItemMenuVia, window: &mut Window, cx: &mut Context<Self>) {
        let Some(palette) = self.conversations_palette() else { return };
        let Some(menu) = palette.model.row_menu(row) else { return };
        let entries = row_menu_entries(&menu);
        palette.row_menu = Some(menu);
        self.context_menu.update(cx, |context_menu, cx| {
            context_menu.set_tokens(None);
            match via {
                ItemMenuVia::Press(event) => context_menu.open_on_press(event, entries, window, cx),
                ItemMenuVia::Key(_) => context_menu.open(via.at(), entries, window, cx),
            }
            if let Some(menu) = context_menu.menu() {
                menu.update(cx, |menu, _| menu.set_hit_targets(super::menu_item_name));
            }
        });
        cx.notify();
    }

    /// The row the open row menu belongs to, for the dump's ` row=N`.
    pub(super) fn row_menu_row(&self) -> Option<usize> {
        match &self.overlay {
            Overlay::Palette { kind: PaletteKind::Conversations(palette), .. } => palette.row_menu.as_ref().map(|menu| menu.row),
            Overlay::Closed
            | Overlay::SessionsOpening(_)
            | Overlay::Palette { .. }
            | Overlay::ProfileMenu
            | Overlay::ContextMenu { .. }
            | Overlay::CloseConfirm { .. }
            | Overlay::LinkConfirm { .. }
            | Overlay::RuleEditor => None,
        }
    }

    /// An item of a row menu was chosen (the menu has closed, giving focus
    /// back to the palette's filter): false when no row menu was open.
    pub(super) fn row_menu_selected(&mut self, key: &ItemKey, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(palette) = self.conversations_palette() else { return false };
        let Some(menu) = palette.row_menu.take() else { return false };
        let Some(item) = menu.items.iter().find(|item| key == &ItemKey::from(item.action.label())) else { return true };
        if item.refused.is_some() {
            return true;
        }
        let listed = menu.listed;
        match item.action {
            RowAction::Rename => {
                let Some(palette) = self.take_conversations() else { return true };
                self.palette.close(window, cx);
                self.ask_listed_title(palette, listed, window, cx);
            }
            RowAction::Archive => {
                let (profile, host) = (palette.profile.name.clone(), palette.host.clone());
                let facts = self.conversation_facts(cx);
                match archive_plan(&listed.id, &profile, &host, &facts) {
                    ArchivePlan::Refused(why) => self.show_notice(why.to_string(), cx),
                    ArchivePlan::Archive => self.archive_listed(listed, Tidying::Archive, true, cx),
                }
            }
            RowAction::Unarchive => self.archive_listed(listed, Tidying::Unarchive, false, cx),
        }
        true
    }

    /// Sends `AGENT_ARCHIVE` for `listed` through the palette's lister,
    /// waiting for its answer as `tidying`.
    fn archive_listed(&mut self, listed: Listed, tidying: fn(Listed) -> Tidying, archived: bool, cx: &mut Context<Self>) {
        let Some(palette) = self.conversations_palette() else { return };
        let lister = palette.lister.clone();
        palette.tidying = Some(tidying(listed.clone()));
        lister.update(cx, |agent, cx| agent.archive_listed(&listed.id, archived, cx));
    }

    /// Sends `AGENT_RENAME` for `listed` through the palette's lister.
    pub(super) fn rename_listed(&mut self, listed: &Listed, title: &str, cx: &mut Context<Self>) {
        let Some(palette) = self.conversations_palette() else { return };
        let lister = palette.lister.clone();
        palette.tidying = Some(Tidying::Rename);
        lister.update(cx, |agent, cx| agent.rename_listed(&listed.id, title, cx));
    }

    /// The lister answered an archive, unarchive or rename: the notice
    /// line says what was done, and the list is asked for again, or an
    /// unarchived conversation opens; a refusal goes to the notice line,
    /// the palette staying as it is.
    fn conversations_tidied(&mut self, AgentTidied(_, outcome): AgentTidied, window: &mut Window, cx: &mut Context<Self>) {
        let Some(palette) = self.conversations_palette() else { return };
        // The answer to a request of a palette closed since waits on
        // nothing here.
        let Some(tidying) = palette.tidying.take() else { return };
        if let Err(why) = outcome {
            self.show_notice(why, cx);
            return;
        }
        match tidying {
            Tidying::Archive(listed) => {
                self.show_notice(archived_notice(&listed), cx);
                self.conversations_list_again(cx);
            }
            Tidying::Unarchive(listed) => {
                self.show_notice(unarchived_notice(&listed), cx);
                self.conversations_list_again(cx);
            }
            Tidying::Open(listed) => {
                self.show_notice(unarchived_notice(&listed), cx);
                self.open_listed(listed, window, cx);
            }
            Tidying::Rename => self.conversations_list_again(cx),
        }
    }

    /// Shows conversations palette `palette` again, as it was (the rename
    /// prompt over it closed).
    pub(super) fn reshow_conversations(&mut self, palette: Box<ConversationsPalette>, window: &mut Window, cx: &mut Context<Self>) {
        let title = palette.model.title();
        let empty = palette.model.empty_text().map(SharedString::from);
        let view = cx.new(|cx| {
            Palette::list_grouped(vec![PaletteGroup::unnamed(Vec::new())], title, empty, cx).with_row_menus(cx)
        });
        self.show_palette(view, PaletteKind::Conversations(palette), window, cx);
        self.show_conversations(false, cx);
    }

    /// Empties the open palette's filter (the question's rows are no
    /// conversation's).
    fn clear_palette_filter(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.palette.view().cloned() else { return };
        let input = view.read(cx).input(cx);
        input.update(cx, |input, cx| input.set_text("", cx));
    }

    /// Activates the tab of `at` and focuses that zone.
    pub(super) fn show_zone(&mut self, at: ZoneAt, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(Pick::Tab(at.tab), window, cx);
        if let Some(zones) = self.tab_zones(at.tab) {
            zones.update(cx, |zones, cx| zones.focus_zone(at.zone, window, cx));
        }
    }

    /// The pane `at` takes conversation `id` (decision 5's `Here`): a
    /// choosing zone chooses it; a stopped zone shows the chooser that
    /// listed it, its own session closed, or, listed through another zone's
    /// agent, a new session continuing it.
    fn open_here(&mut self, at: ZoneAt, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut palette) = self.take_conversations() else { return };
        self.dismiss_overlay(window, cx);
        palette.record_chosen(cx);
        let Some(zones) = self.tab_zones(at.tab) else { return };
        let Some(agent) = zones.read(cx).agent_of(at.zone, cx) else { return };
        if agent.read(cx).model().is_choosing() {
            // It listed for itself: it is the lister, and a chooser started
            // for the list while this zone was still starting is no longer
            // wanted.
            palette.close_chooser(cx);
            agent.update(cx, |agent, cx| agent.choose(Some(id), cx));
        } else if let Some(chooser) = palette.chooser {
            chooser.update(cx, |agent, cx| agent.choose(Some(id), cx));
            zones.update(cx, |zones, cx| zones.replace_agent(at.zone, chooser, window, cx));
        } else {
            let dir = listed_in(&palette.lister, palette.listed_dir().map(Path::to_path_buf), cx);
            agent.update(cx, |agent, cx| agent.continue_listed(&id, dir, cx));
        }
        self.show_zone(at, window, cx);
    }

    /// The question's answer (decision 5's `Ask`): conversation `id` opens
    /// in a split of the pane or a new tab, the chooser taking it or a new
    /// session continuing it.
    fn open_placed(&mut self, id: String, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let Some(palette) = self.take_conversations() else { return };
        self.dismiss_overlay(window, cx);
        let ConversationsPalette { profile, host, dir, from, lister, chooser, .. } = *palette;
        let listed_dir = dir.dir().map(Path::to_path_buf);
        let agent = match chooser {
            Some(chooser) => {
                chooser.update(cx, |agent, cx| agent.choose(Some(id), cx));
                chooser
            }
            None => {
                // It brings the values it last had here
                // (`agents-option-restore-fresh`, decision 3).
                let kept = crate::session::AgentOptionsStore::brought(&host, &id, cx);
                let cwd = listed_in(&lister, listed_dir, cx);
                let request =
                    NewAgent::Continuing { profile: profile.clone(), host: host.clone(), cwd, conversation: id, kept, rules_paused: false };
                self.starts.agent(request, cx)
            }
        };
        // Recorded once the conversation is placed, not before: a split
        // that can't be made opens nothing.
        let recorded = host.clone();
        if self.place_agent(profile, host, from, agent, place, window, cx) {
            record_chosen(&dir, &recorded, cx);
        }
    }

    /// Agent `agent` of `profile` on `host` opens in `place`: a split of
    /// pane `from`, or a new tab. A pane gone or too small ends it, and the
    /// notice line says why; whether it was placed is what comes back.
    #[allow(
        clippy::too_many_arguments,
        reason = "the conversations palette and a fork's question each hold these apart; a struct would be built only to be taken apart here"
    )]
    pub(super) fn place_agent(
        &mut self,
        profile: Profile,
        host: Host,
        from: ZoneAt,
        agent: Entity<Agent>,
        place: Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let axis = match place {
            Place::SplitRight => SplitAxis::Horizontal,
            Place::SplitDown => SplitAxis::Vertical,
            Place::NewTab => {
                self.insert_zone_tab(profile, host, ZoneStart::Agent(agent), true, window, cx);
                return true;
            }
        };
        let spec = ZoneSpec::of(profile, host, Self::settings(cx));
        let split = self.tab_zones(from.tab).is_some_and(|zones| {
            zones.update(cx, |zones, cx| zones.split_zone_with(from.zone, axis, spec, ZoneStart::Agent(agent.clone()), window, cx))
        });
        if !split {
            // The pane went, or got too small: the conversation's agent
            // goes too, and the notice says why.
            agent.update(cx, |agent, _| agent.close());
            self.show_notice("the zone can't be split now; the conversation wasn't opened".into(), cx);
        }
        split
    }
}
