//! Rewind and Fork from the window (OpenSpec change
//! `agents-air-session-management`, decisions 5 and 10): the rewind and
//! fork palettes an agent zone's `agent_rewind` and `agent_fork` open, the
//! question of where a fork opens, and the "Rename conversation" prompt a
//! conversations palette row's menu asks for (G24), which gives the
//! palette back when it closes.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{AppContext as _, Context, Window};

use crate::agent::conversations::{Listed, Place, RenameTarget, ZoneAt, rename_target};
use crate::agent::model::{FORK_PLACE_TITLE, REWIND_PALETTE_TITLE, FORK_PALETTE_TITLE, STOP_TASK_PALETTE_TITLE, stop_task_rows};
use crate::agent::model::sent::{SHOW_SENT_PALETTE_TITLE, SentChoice, ShownBy};
use crate::config::Profile;
use crate::palette_rows::PaletteRow;
use crate::picker::{Palette, PromptRequest, SubmitFn};
use crate::server::Host;
use crate::zone_view::{NewAgent, SplitAxis};

use super::conversations::ConversationsPalette;
use super::{Overlay, PaletteKind, Workspace};

/// Where a fork from `from` opens: its conversation `conversation` in
/// `cwd`, continued by `profile` on `host`, and whether the pane can
/// split (`splits`).
pub(super) struct ForkPlace {
    from: ZoneAt,
    profile: Profile,
    host: Host,
    conversation: String,
    cwd: String,
    splits: bool,
}

/// The "Rename conversation" prompt over a conversations palette: the
/// palette, the row's conversation, and the title the prompt submitted
/// (none while it is open, or when it closed without one).
pub(super) struct RenameConversation {
    palette: Box<ConversationsPalette>,
    listed: Listed,
    title: Rc<RefCell<Option<String>>>,
}

/// A palette row with only a label.
fn label_row(label: impl Into<gpui::SharedString>, disabled: bool) -> PaletteRow {
    PaletteRow { label: label.into(), detail: None, shortcut: None, disabled }
}

impl Workspace {
    /// `agent_rewind` in zone `from`: its user messages that offer Rewind,
    /// newest first; nothing when there is none.
    pub(super) fn open_rewind_palette(&mut self, from: ZoneAt, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.tab_zones(from.tab).and_then(|zones| zones.read(cx).agent_of(from.zone, cx)) else { return };
        let rows = agent.read(cx).model().rewind_rows();
        if rows.is_empty() {
            return;
        }
        let entries = rows.iter().filter_map(|row| row.entry).collect();
        let rows = rows.into_iter().map(|row| label_row(row.label, false)).collect();
        let palette = cx.new(|cx| Palette::list(rows, REWIND_PALETTE_TITLE, cx));
        self.show_palette(palette, PaletteKind::AgentRewind { from, entries }, window, cx);
    }

    /// `agent_fork` in zone `from`: the whole conversation while it forks,
    /// then its user messages that offer Fork; nothing when there is none.
    pub(super) fn open_fork_palette(&mut self, from: ZoneAt, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.tab_zones(from.tab).and_then(|zones| zones.read(cx).agent_of(from.zone, cx)) else { return };
        let rows = agent.read(cx).model().fork_rows();
        if rows.is_empty() {
            return;
        }
        let entries = rows.iter().map(|row| row.entry).collect();
        let rows = rows.into_iter().map(|row| label_row(row.label, false)).collect();
        let palette = cx.new(|cx| Palette::list(rows, FORK_PALETTE_TITLE, cx));
        self.show_palette(palette, PaletteKind::AgentFork { from, entries }, window, cx);
    }

    /// `agent_stop_task` in zone `from` (OpenSpec change
    /// `agents-air-background-work`, decision 10): the tasks its agent can
    /// stop now, in the agent's order; nothing when there is none.
    pub(super) fn open_stop_task_palette(&mut self, from: ZoneAt, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.tab_zones(from.tab).and_then(|zones| zones.read(cx).agent_of(from.zone, cx)) else { return };
        let rows = stop_task_rows(&agent.read(cx).model().stoppable_tasks());
        if rows.is_empty() {
            return;
        }
        let ids = rows.iter().map(|row| row.id.clone()).collect();
        let rows = rows
            .into_iter()
            .map(|row| PaletteRow { label: row.label.into(), detail: Some(row.detail.into()), shortcut: None, disabled: false })
            .collect();
        let palette = cx.new(|cx| Palette::list(rows, STOP_TASK_PALETTE_TITLE, cx));
        self.show_palette(palette, PaletteKind::AgentStopTask { from, ids }, window, cx);
    }

    /// `agent_show_sent_file` in zone `from` (OpenSpec change
    /// `agents-mcp-server`, decision 14): the files sent in the conversation
    /// it shows that can be shown in their folder, newest first, each by its
    /// name and its path; nothing when there is none.
    pub(super) fn open_sent_palette(&mut self, from: ZoneAt, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.tab_zones(from.tab).and_then(|zones| zones.read(cx).agent_of(from.zone, cx)) else { return };
        let choices = agent.read(cx).sent_choices();
        if choices.is_empty() {
            return;
        }
        let (rows, files) = choices
            .into_iter()
            .map(|SentChoice { name, at }| {
                let detail = Some(at.path.clone().into());
                (PaletteRow { label: name.into(), detail, shortcut: None, disabled: false }, at)
            })
            .unzip();
        let palette = cx.new(|cx| Palette::list(rows, SHOW_SENT_PALETTE_TITLE, cx));
        self.show_palette(palette, PaletteKind::AgentSent { from, files }, window, cx);
    }

    /// `AGENT_FORKED` for zone `from` (decision 5): the question of where
    /// conversation `conversation` opens, as a chosen conversation's from
    /// a zone whose agent runs. The zone gone, the fork is left to the
    /// conversations palette.
    pub(super) fn ask_fork_place(
        &mut self,
        from: ZoneAt,
        conversation: String,
        cwd: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(zones) = self.tab_zones(from.tab) else { return };
        let (profile, host, splits) = {
            let zones = zones.read(cx);
            let Some(zone) = zones.zone(from.zone) else { return };
            let config = Self::settings(cx);
            // The config's profile of that name, else the zone's as last
            // seen (as the conversations palette takes it).
            let profile = config
                .profile_index(&zone.profile.name)
                .map_or_else(|| zone.profile.clone(), |ix| config.profiles[ix].clone());
            let splits = zones.can_split(from.zone, SplitAxis::Horizontal, window, cx)
                || zones.can_split(from.zone, SplitAxis::Vertical, window, cx);
            (profile, zone.host.clone(), splits)
        };
        let rows = Place::ALL.iter().map(|place| label_row(place.label(), place.splits() && !splits)).collect();
        let palette = cx.new(|cx| Palette::list(rows, FORK_PLACE_TITLE, cx));
        let place = ForkPlace { from, profile, host, conversation, cwd, splits };
        self.show_palette(palette, PaletteKind::ForkPlace(Box::new(place)), window, cx);
    }

    /// Row `ix` of the rewind or fork palette, or of a fork's question.
    pub(super) fn points_confirmed(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Overlay::Palette { kind, .. } = &self.overlay else { return };
        match kind {
            PaletteKind::AgentRewind { from, entries } => {
                let (from, entry) = (*from, entries.get(ix).copied());
                self.dismiss_overlay(window, cx);
                let agent = self.tab_zones(from.tab).and_then(|zones| zones.read(cx).agent_of(from.zone, cx));
                if let (Some(agent), Some(entry)) = (agent, entry) {
                    agent.update(cx, |agent, cx| agent.ask_rewind(entry, cx));
                }
            }
            PaletteKind::AgentFork { from, entries } => {
                let (from, entry) = (*from, entries.get(ix).copied());
                self.dismiss_overlay(window, cx);
                let agent = self.tab_zones(from.tab).and_then(|zones| zones.read(cx).agent_of(from.zone, cx));
                if let (Some(agent), Some(entry)) = (agent, entry) {
                    agent.update(cx, |agent, cx| agent.fork(entry, cx));
                }
            }
            PaletteKind::AgentStopTask { from, ids } => {
                let (from, id) = (*from, ids.get(ix).cloned());
                self.dismiss_overlay(window, cx);
                let agent = self.tab_zones(from.tab).and_then(|zones| zones.read(cx).agent_of(from.zone, cx));
                if let (Some(agent), Some(id)) = (agent, id) {
                    agent.update(cx, |agent, cx| agent.stop_task(&id, cx));
                }
            }
            PaletteKind::AgentSent { from, files } => {
                let (from, file) = (*from, files.get(ix).cloned());
                self.dismiss_overlay(window, cx);
                let agent = self.tab_zones(from.tab).and_then(|zones| zones.read(cx).agent_of(from.zone, cx));
                if let (Some(agent), Some(file)) = (agent, file) {
                    agent.update(cx, |agent, cx| agent.show_sent(file, ShownBy::Palette, cx));
                }
            }
            PaletteKind::ForkPlace(place) => {
                let Some(&chosen) = Place::ALL.get(ix) else { return };
                if chosen.splits() && !place.splits {
                    return;
                }
                let Overlay::Palette { kind: PaletteKind::ForkPlace(place), .. } =
                    std::mem::replace(&mut self.overlay, Overlay::Closed)
                else {
                    return;
                };
                self.dismiss_overlay(window, cx);
                let ForkPlace { from, profile, host, conversation, cwd, .. } = *place;
                // A fork is a new conversation, so it has no record yet
                // (`agents-option-restore-fresh`); looked up all the same.
                let kept = crate::session::AgentOptionsStore::brought(&host, &conversation, cx);
                let request = NewAgent::Continuing {
                    profile: profile.clone(),
                    host: host.clone(),
                    cwd: Some(PathBuf::from(cwd)),
                    conversation,
                    kept,
                };
                let agent = self.starts.agent(request, cx);
                self.place_agent(profile, host, from, agent, chosen, window, cx);
            }
            PaletteKind::NewTab { .. }
            | PaletteKind::Commands { .. }
            | PaletteKind::Prompt
            | PaletteKind::Sessions { .. }
            | PaletteKind::SplitProfile { .. }
            | PaletteKind::Conversations(_)
            | PaletteKind::ConversationsProfile { .. }
            | PaletteKind::AgentOptions { .. }
            | PaletteKind::AgentTarget { .. }
            | PaletteKind::Directory(_)
            | PaletteKind::RenameConversation(_) => {}
        }
    }

    /// Asks for listed conversation `listed`'s new title in the "Rename
    /// conversation" prompt, holding its title, over the conversations
    /// palette `palette`, which comes back when the prompt closes.
    pub(super) fn ask_listed_title(
        &mut self,
        palette: Box<ConversationsPalette>,
        listed: Listed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = Rc::new(RefCell::new(None));
        let submitted = title.clone();
        let submit: SubmitFn = Rc::new(move |text, _| *submitted.borrow_mut() = Some(text));
        let initial = listed.title.clone().unwrap_or_default();
        let request = PromptRequest { label: "Rename conversation".into(), initial, submit };
        let prompt = cx.new(|cx| Palette::prompt(request, cx));
        let rename = RenameConversation { palette, listed, title };
        self.show_palette(prompt, PaletteKind::RenameConversation(Box::new(rename)), window, cx);
    }

    /// The rename prompt closed (submitted, or not): a title that isn't
    /// blank goes to the zone that shows the conversation, or as
    /// `AGENT_RENAME` through the lister (decision 7); either way the
    /// conversations palette comes back. False when no rename prompt was
    /// open.
    pub(super) fn rename_prompt_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !matches!(&self.overlay, Overlay::Palette { kind: PaletteKind::RenameConversation(_), .. }) {
            return false;
        }
        let Overlay::Palette { kind: PaletteKind::RenameConversation(rename), .. } =
            std::mem::replace(&mut self.overlay, Overlay::Closed)
        else {
            return false;
        };
        self.palette.close(window, cx);
        let RenameConversation { palette, listed, title } = *rename;
        let title = title.borrow_mut().take().map(|title| title.trim().to_string()).filter(|title| !title.is_empty());
        let facts = self.conversation_facts(cx);
        let target = rename_target(&listed.id, &palette.profile_name(), palette.host(), &facts);
        self.reshow_conversations(palette, window, cx);
        let Some(title) = title else { return true };
        match target {
            RenameTarget::Zone(at) => {
                if let Some(agent) = self.tab_zones(at.tab).and_then(|zones| zones.read(cx).agent_of(at.zone, cx)) {
                    agent.update(cx, |agent, cx| agent.rename(title, cx));
                }
                self.conversations_list_again(cx);
            }
            RenameTarget::Listed => self.rename_listed(&listed, &title, cx),
        }
        true
    }

    /// Ends the agent a conversations palette under the rename prompt
    /// started, which no choice took (the prompt replaced, the window
    /// closing).
    pub(super) fn close_rename_chooser(&mut self, cx: &mut Context<Self>) {
        if let Overlay::Palette { kind: PaletteKind::RenameConversation(rename), .. } = &mut self.overlay {
            rename.palette.close_chooser(cx);
        }
    }
}
