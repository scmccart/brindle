//! The directory palette (OpenSpec changes `agents-directory-picker` and
//! `profiles-ask-directory`): the shell that opens it for a new zone of
//! either kind whose profile asks for its directory, runs its lookups on the
//! host's terminal server off the UI thread, and starts the tab or split
//! with what was chosen. What it shows and what a choice
//! means are [`DirectoryModel`]'s (`directory_palette.rs`); this gathers,
//! calls and applies (`fcis R1`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{App, AppContext as _, BorrowAppContext as _, Context, Subscription, Task, Window};

use brindle_term_core::shell_integration::PathStyle;
use brindle_ui::TextInputEvent;

use crate::directory_palette::{DirChoice, DirectoryModel, Opening, Unanswered, home_start};
use crate::agent::spawn::OpenedBy;
use crate::config::{Profile, ProfileKind, expand_tilde};
use crate::ids::{TabId, ZoneId};
use crate::palette_rows::PaletteGroup;
use crate::picker::Palette;
use crate::server::Host;
use crate::server::client::{DirsError, shared};
use crate::session::{AgentOptionsStore, RecentStore};
use crate::start_dir::{Requested, remote_default};
use crate::terminal::process::LOCAL_PATH_STYLE;
use crate::zone_view::{NewAgent, NewTerminal, SplitAxis, ZoneSpec, ZoneStart};

use super::{Overlay, PaletteKind, Workspace};

/// How long a lookup waits for its host: past this the rows stay unchecked
/// (`Lookups::Unreachable`).
const LOOKUP_LIMIT: Duration = Duration::from_secs(10);

/// What a choice starts: a new tab, or a split of a zone of a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DirThen {
    Tab,
    Split { tab: TabId, zone: ZoneId, axis: SplitAxis },
}

/// The open directory palette: its model, and what a choice starts.
pub(super) struct DirectoryPalette {
    pub(super) model: DirectoryModel,
    profile: Profile,
    host: Host,
    style: PathStyle,
    then: DirThen,
    /// The lookup in flight; dropped with the palette.
    lookup: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// `dir` recorded as one an agent started in on `host`. A directory that
/// isn't UTF-8 isn't recorded (the file is TOML).
pub(super) fn record_dir(host: &Host, dir: &Path, cx: &mut App) {
    let Some(text) = dir.to_str() else {
        log::debug!("not recording {}: it isn't UTF-8", dir.display());
        return;
    };
    let style = host.path_style(LOCAL_PATH_STYLE);
    cx.update_global(|store: &mut RecentStore, _| store.record(host, text, style));
}

/// The directory a profile pins with a non-empty `cwd`, as its host reads it.
pub(super) fn pinned(profile: &Profile) -> Option<PathBuf> {
    let pins = profile.cwd.as_deref().is_some_and(|dir| !dir.is_empty());
    profile.working_directory(dirs::home_dir().as_deref()).filter(|_| pins)
}

/// The palette's `profile directory` row for `profile` on `host`: its
/// non-empty `cwd`, `~` expanded to `local_home` on this machine and left
/// for a remote's core to expand.
fn profile_dir(profile: &Profile, host: &Host, local_home: Option<&Path>) -> Option<String> {
    let dir = profile.cwd.as_deref().filter(|dir| !dir.is_empty())?;
    Some(if host.is_local() { expand_tilde(dir, local_home).to_string_lossy().into_owned() } else { dir.to_owned() })
}

impl Workspace {
    /// Opens the directory palette for a new zone of `profile` (of either
    /// kind) on `host`, which `then` starts once a directory is chosen. The
    /// rows are the profile's `cwd` (when it sets one), `active` (the
    /// caller's: the active zone's directory for a tab, the split zone's for
    /// a split, each only when it runs on `host`), the host's recent
    /// directories and home; the lookups fill in as the host answers.
    pub(super) fn ask_directory(
        &mut self,
        profile: Profile,
        host: Host,
        then: DirThen,
        active: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let style = host.path_style(LOCAL_PATH_STYLE);
        let local_home = dirs::home_dir();
        let home = local_home.as_ref().filter(|_| host.is_local()).map(|home| home.to_string_lossy().into_owned());
        let profile_dir = profile_dir(&profile, &host, local_home.as_deref());
        let active = active.map(|dir| dir.to_string_lossy().into_owned());
        let recent = cx.global::<RecentStore>().for_host(&host).to_vec();
        let remote_dir = remote_default(Self::settings(cx), &host).map(str::to_owned);
        let model = DirectoryModel::new(Opening {
            profile: profile.name.clone(),
            host: (!host.is_local()).then(|| host.name()),
            style,
            home,
            profile_dir,
            active,
            remote_dir,
            recent,
        });
        let palette = cx.new(|cx| Palette::list_grouped(model.groups(), model.title(), None, cx).completing());
        let input = palette.read(cx).input(cx);
        let subscriptions = vec![cx.subscribe_in(&input, window, |this, input, event: &TextInputEvent, _, cx| match event {
            TextInputEvent::Changed => {
                let text = input.read(cx).text().to_string();
                this.directory_changed(|model| model.set_query(&text), cx);
            }
        })];
        let state = DirectoryPalette { model, profile, host, style, then, lookup: None, _subscriptions: subscriptions };
        self.show_palette(palette, PaletteKind::Directory(Box::new(state)), window, cx);
        self.directory_lookup(cx);
    }

    /// The open directory palette, if that is what shows.
    pub(super) fn directory_palette(&mut self) -> Option<&mut DirectoryPalette> {
        match &mut self.overlay {
            Overlay::Palette { kind: PaletteKind::Directory(palette), .. } => Some(palette),
            Overlay::Closed
            | Overlay::SessionsOpening(_)
            | Overlay::Palette { .. }
            | Overlay::Settings
            | Overlay::ProfileMenu
            | Overlay::ContextMenu { .. }
            | Overlay::CloseConfirm { .. }
            | Overlay::LinkConfirm { .. } => None,
        }
    }

    /// Applies `change` to the model and shows its rows, the highlighted row
    /// kept by what it stands for, then asks for the lookup it now wants.
    fn directory_changed(&mut self, change: impl FnOnce(&mut DirectoryModel), cx: &mut Context<Self>) {
        let Some(view) = self.palette.view().cloned() else { return };
        let highlighted = view.read(cx).highlighted(cx);
        let Some(palette) = self.directory_palette() else { return };
        let row = highlighted.and_then(|ix| palette.model.row_at(ix));
        change(&mut palette.model);
        let groups: Vec<PaletteGroup> = palette.model.groups();
        let keep = row.and_then(|row| palette.model.position_of(&row));
        view.update(cx, |view, cx| view.set_groups(groups, None, keep, cx));
        cx.notify();
        self.directory_lookup(cx);
    }

    /// Sends the lookup the model wants, if one is, on the background
    /// executor: the connection to the host may have to be made first, and
    /// a lookup waits for the host (`process R13`).
    fn directory_lookup(&mut self, cx: &mut Context<Self>) {
        let local = crate::server::LocalServer::get(cx).clone();
        let Some(palette) = self.directory_palette() else { return };
        let Some(lookup) = palette.model.next_lookup() else { return };
        let host = palette.host.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let connection = shared(&host, &local).map_err(|why| Unanswered::Failed(format!("{why:#}")))?;
                    connection.find_dirs_within(lookup.check, lookup.complete, Some(LOOKUP_LIMIT)).map_err(|why| match why {
                        DirsError::NotOffered => Unanswered::NotOffered,
                        DirsError::Failed(why) => Unanswered::Failed(why),
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                // Another palette may be open by now; its model has nothing in flight.
                this.directory_changed(|model| model.answered(result), cx);
            })
            .ok();
        });
        if let Some(palette) = self.directory_palette() {
            palette.lookup = Some(task);
        }
    }

    /// Tab on row `ix`: the filter takes the text the model completes it to.
    pub(super) fn directory_complete(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(text) = self.directory_palette().and_then(|palette| palette.model.complete(ix)) else { return };
        let Some(view) = self.palette.view().cloned() else { return };
        let input = view.read(cx).input(cx);
        input.update(cx, |input, cx| input.set_text(&text, cx));
        // `set_text` emits no change: the model is told here.
        self.directory_changed(|model| model.set_query(&text), cx);
    }

    /// `picker_kill` on row `ix`: a recent directory is forgotten.
    pub(super) fn directory_forget(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(palette) = self.directory_palette() else { return };
        let (host, style) = (palette.host.clone(), palette.style);
        let mut forgotten = None;
        self.directory_changed(|model| forgotten = model.forget(ix), cx);
        if let Some(dir) = forgotten {
            cx.update_global(|store: &mut RecentStore, _| store.forget(&host, &dir, style));
        }
    }

    /// Enter on row `ix`: the tab or split starts in the directory chosen,
    /// or as it always did for the home row. A row that can't be chosen
    /// (not found, refused) does nothing.
    pub(super) fn directory_confirmed(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(palette) = self.directory_palette() else { return };
        let Some(choice) = palette.model.confirm(ix) else { return };
        let DirectoryPalette { profile, host, then, .. } = {
            let Overlay::Palette { kind: PaletteKind::Directory(palette), .. } = std::mem::replace(&mut self.overlay, Overlay::Closed)
            else {
                return;
            };
            *palette
        };
        self.dismiss_overlay(window, cx);
        // A directory chosen is the host's most recent, for both kinds; home
        // isn't recorded.
        if let DirChoice::In(dir) = &choice {
            record_dir(&host, dir, cx);
        }
        // Home is named, never no directory, which would be the profile's
        // `cwd` or the remote's (`home_start`).
        let home = || home_start(host.is_local(), dirs::home_dir());
        let (start, what) = match profile.kind() {
            ProfileKind::Terminal => {
                let cwd = match choice {
                    // Required: refused rather than started anywhere else.
                    DirChoice::In(dir) => Some(Requested::chosen(dir)),
                    DirChoice::Home => home().map(Requested::path),
                };
                let request = NewTerminal { profile: profile.clone(), host: host.clone(), command: None, cwd };
                let config = Self::settings(cx).clone();
                (ZoneStart::Terminal(self.starts.terminal(request, &config, cx)), "shell")
            }
            ProfileKind::Agent => {
                let remembered = AgentOptionsStore::starting(&profile, cx);
                let (profile, host) = (profile.clone(), host.clone());
                let request = match choice {
                    DirChoice::In(dir) => NewAgent::Chosen { profile, host, dir, remembered },
                    DirChoice::Home => {
                        let (opened, cwd) = (OpenedBy::Window, home());
                        NewAgent::Spawn { profile, host, cwd, opened, first: None, remembered, options: Vec::new() }
                    }
                };
                (ZoneStart::Agent(self.starts.agent(request, cx)), "agent")
            }
        };
        match then {
            DirThen::Tab => {
                self.insert_zone_tab(profile, host, start, true, window, cx);
            }
            DirThen::Split { tab, zone, axis } => {
                let spec = ZoneSpec::of(profile, host, Self::settings(cx));
                let started = match &start {
                    ZoneStart::Terminal(terminal) => ZoneStart::Terminal(terminal.clone()),
                    ZoneStart::Agent(agent) => ZoneStart::Agent(agent.clone()),
                };
                let split = self
                    .tab_zones(tab)
                    .is_some_and(|zones| zones.update(cx, |zones, cx| zones.split_zone_with(zone, axis, spec, start, window, cx)));
                if !split {
                    // The zone went, or got too small meanwhile.
                    match started {
                        ZoneStart::Terminal(terminal) => terminal.update(cx, |terminal, _| terminal.close()),
                        ZoneStart::Agent(agent) => agent.update(cx, |agent, _| agent.close()),
                    }
                    self.show_notice(format!("the zone can't be split now; the {what} wasn't started"), cx);
                }
            }
        }
    }
}

#[cfg(test)]
impl Workspace {
    /// Chooses the open directory palette's home row, as a test that isn't
    /// about the palette answers it. False when none is open.
    pub(crate) fn choose_home_directory(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(ix) = self.directory_palette().and_then(|palette| {
            let last = palette.model.layout().len().checked_sub(1)?;
            (palette.model.confirm(last) == Some(DirChoice::Home)).then_some(last)
        }) else {
            return false;
        };
        self.directory_confirmed(ix, window, cx);
        true
    }
}
