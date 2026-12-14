//! Follows: https://ui.shadcn.com/docs/components/command
//!
//! `Command`: shadcn's command, a filterable list of items under group
//! headings, for palettes.
//!
//! An entity the owner creates with its groups and keeps, renders inline, in
//! a dialog or in a popover, and subscribes to: [`CommandEvent::Confirmed`]
//! carries the chosen item's index in declaration order across the groups
//! (`Command::item` finds it again), and [`CommandEvent::Cancelled`] reports
//! Escape. A filter [`TextInput`] behind an [`Icon::Search`] sits above the
//! list and has the focus; typing filters the items by [`filter`]'s
//! case-insensitive subsequence match, keeping their order, hiding groups
//! left with no items and showing a message when nothing matches. Each
//! change to the filter highlights the first match ([`CommandRows`]); an
//! owner that replaces the items ([`Command::set_groups`]) can name the item
//! to keep highlighted instead. A
//! group can take a separator above it ([`CommandGroup::separator`]),
//! shadcn's `CommandSeparator`: a line across the list, shown only while
//! the groups on both sides of it list items.
//!
//! The list is a `gpui::list`, since headings and items differ in height
//! and palettes can be long. Separators are rows too, but have no rank, so
//! the highlight passes over them. Up and down (also ctrl-p/ctrl-n) move the
//! highlight over the enabled matches and wrap at the ends; home and end go
//! to the text input's own bindings, which are nearer the focus. The pointer
//! highlights the item under it, and the highlight is scrolled into view
//! (`ListState::scroll_to_reveal_item` on the row [`CommandRows::row_of`]
//! gives). Enter or a click confirms the highlighted item.
//!
//! Brindle addition (G24): `Command::set_item_menus`, an item's Context Menu: the owner is told of a secondary press on an item, shift-F10 on the highlighted one, or assistive technology's context-menu request on one, and opens a `ContextMenu` for it.
//!
//! G24 was approved in OpenSpec change `agents-air-session-management`:
//! the reference's items have one action and no menu, so an owner that
//! takes item menus ([`Command::set_item_menus`]) gets
//! [`CommandEvent::ItemMenu`] and opens shadcn's Context Menu
//! ([`ContextMenu`](crate::components::context_menu::ContextMenu)) on the
//! item.
//!
//! Escape is bound to `Dismiss` in the `UiCommand` context, nearer the focus
//! than an overlay's `UiLayer` binding, so the command list alone sees it and
//! emits `Cancelled`; a hosting `ManagedView` emits `DismissEvent` in
//! response, and an inline list still reports it. An outside press on a
//! hosting overlay dispatches `Dismiss` to the focused input and arrives the
//! same way.
//!
//! [`filter`]: crate::filter::filter

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    InteractiveElement, IntoElement, ListAlignment, ListSizingBehavior, ListState, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement, Pixels, Point, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, div, list, prelude::FluentBuilder, px, rems,
};

use crate::actions::{Dismiss, ListConfirm, ListDown, ListFirst, ListItemMenu, ListLast, ListUp};
use crate::a11y::{Assistive, Role, Semantic as _, Semantics};
use crate::components::select::{option_id, option_semantics};
use crate::components::{DISABLED_OPACITY, ItemKey, inert_press};
use crate::filter::filter;
use crate::icon::Icon;
use crate::primitives::focus_visible::{Modality, set_modality};
use crate::primitives::hit_targets::HitTargetExt;
use crate::primitives::nav::ListNav;
use crate::style::{
    COMMAND_LIST_MAX_HEIGHT, COMMAND_SEPARATOR_HEIGHT, MUTED_ICON_OPACITY, command_row_insets, command_style,
};
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::ActiveTheme;

// ---- pure --------------------------------------------------------------------

/// One item of a command list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandItem {
    /// The item's identity across a replacement of the groups: its label
    /// unless the owner gives it one ([`CommandItem::key`]).
    pub key: ItemKey,
    pub label: SharedString,
    /// A line under the label, in the muted colour.
    pub detail: Option<SharedString>,
    /// Shown at the right, in the muted colour.
    pub shortcut: Option<SharedString>,
    /// A disabled item is listed muted and can't be highlighted or
    /// confirmed.
    pub disabled: bool,
    /// Drawn with a check at the right, as shadcn's combobox marks its
    /// chosen value.
    pub checked: bool,
}

impl CommandItem {
    /// An item labelled, and keyed, `label`.
    pub fn new(label: impl Into<SharedString>) -> Self {
        let label = label.into();
        Self { key: ItemKey::new(label.clone()), label, detail: None, shortcut: None, disabled: false, checked: false }
    }

    /// Keys the item by `key` instead of its label.
    pub fn key(mut self, key: impl Into<ItemKey>) -> Self {
        self.key = key.into();
        self
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn shortcut(mut self, shortcut: impl Into<SharedString>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
}

impl From<&str> for CommandItem {
    fn from(label: &str) -> Self {
        Self::new(label.to_string())
    }
}

impl From<String> for CommandItem {
    fn from(label: String) -> Self {
        Self::new(label)
    }
}

impl From<SharedString> for CommandItem {
    fn from(label: SharedString) -> Self {
        Self::new(label)
    }
}

/// A group of items, under a heading or none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandGroup {
    pub heading: Option<SharedString>,
    pub items: Vec<CommandItem>,
    /// A separator above the group, between it and the group before:
    /// shadcn's `<CommandSeparator />` written before this
    /// `<CommandGroup>`. It shows only while both groups list items, so it
    /// does nothing on the first group.
    pub separator: bool,
}

impl CommandGroup {
    /// A group under `heading`.
    pub fn new(heading: impl Into<SharedString>, items: impl IntoIterator<Item = impl Into<CommandItem>>) -> Self {
        Self { heading: Some(heading.into()), items: items.into_iter().map(Into::into).collect(), separator: false }
    }

    /// A group with no heading.
    pub fn unnamed(items: impl IntoIterator<Item = impl Into<CommandItem>>) -> Self {
        Self { heading: None, items: items.into_iter().map(Into::into).collect(), separator: false }
    }

    /// Whether a separator sits above the group.
    pub fn separator(mut self, separator: bool) -> Self {
        self.separator = separator;
        self
    }
}

/// The index across `groups`, in declaration order, of the first item keyed
/// `key`: how a kept item is found in groups that replaced the ones it was
/// chosen from.
pub fn item_keyed(groups: &[CommandGroup], key: &ItemKey) -> Option<usize> {
    groups.iter().flat_map(|group| &group.items).position(|item| item.key == *key)
}

/// Where a command list's scroll goes after its groups are replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    /// Back to the top, as for a change to the filter.
    Top,
    /// The offset stays, and the list moves only as far as `reveal`, the
    /// highlighted row, needs to be in view (no row when nothing is
    /// highlighted).
    Keep { reveal: Option<usize> },
}

/// One row of the filtered list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandRow {
    /// The heading of the group at this index among the groups.
    Heading(usize),
    /// A matching item: its index across the groups, and its rank among
    /// the matches, which the highlight counts in.
    Item { item: usize, rank: usize },
    /// The separator above the group at this index among the groups. It
    /// belongs to no group and has no rank.
    Separator(usize),
}

/// The filtered list: its rows, the matching items and the highlight. Pure,
/// so the entity rebuilds it on each change to the filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandRows {
    rows: Vec<CommandRow>,
    /// The group each row belongs to, by row; none for a separator.
    row_groups: Vec<Option<usize>>,
    /// The matching items' indices across the groups, by rank.
    matches: Vec<usize>,
    /// Whether each match is enabled, by rank.
    enabled: Vec<bool>,
    /// The highlight, as a rank. It wraps.
    nav: ListNav,
}

impl Default for CommandRows {
    fn default() -> Self {
        Self::build(&[], "", None)
    }
}

impl CommandRows {
    /// Filters `groups` by `query` (`filter`'s subsequence match, in order).
    /// A group with no matching item is left out, heading and all; a group
    /// with no heading lists its items alone. A group's separator is listed
    /// above it only when the group just before it lists items too, so a
    /// separator is never first, last or next to another.
    ///
    /// `keep` names the item to highlight, by its index across the groups
    /// (what [`CommandEvent::Confirmed`] carries). It is highlighted when
    /// it matches `query` and is enabled; otherwise, and when `keep` is
    /// `None`, the first enabled match is.
    pub fn build(groups: &[CommandGroup], query: &str, keep: Option<usize>) -> Self {
        let mut rows = Vec::new();
        let mut row_groups = Vec::new();
        let mut matches = Vec::new();
        let mut enabled = Vec::new();
        let mut first = 0;
        // Whether the group before the current one listed items.
        let mut previous_listed = false;
        for (group_ix, group) in groups.iter().enumerate() {
            let hits = filter(query, group.items.iter().map(|item| item.label.as_ref()));
            let listed = !hits.is_empty();
            if listed {
                if group.separator && previous_listed {
                    rows.push(CommandRow::Separator(group_ix));
                    row_groups.push(None);
                }
                if group.heading.is_some() {
                    rows.push(CommandRow::Heading(group_ix));
                    row_groups.push(Some(group_ix));
                }
                for hit in hits {
                    let item = first + hit;
                    rows.push(CommandRow::Item { item, rank: matches.len() });
                    row_groups.push(Some(group_ix));
                    matches.push(item);
                    enabled.push(!group.items[hit].disabled);
                }
            }
            previous_listed = listed;
            first += group.items.len();
        }
        let mut nav = ListNav::new(matches.len(), true);
        nav.first(|rank| enabled[rank]);
        if let Some(rank) = keep.and_then(|item| matches.iter().position(|&m| m == item)).filter(|&rank| enabled[rank]) {
            nav.highlight = Some(rank);
        }
        Self { rows, row_groups, matches, enabled, nav }
    }

    pub fn rows(&self) -> &[CommandRow] {
        &self.rows
    }

    /// How many rows the list shows, headings and separators included.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether nothing matches, when the list shows its empty message and
    /// no heading.
    pub fn is_empty(&self) -> bool {
        self.matches.is_empty()
    }

    /// Whether `row` is the first and whether it is the last listed row of
    /// its group, which take the group's padding above and below it. None
    /// for a separator, which belongs to no group, and past the end.
    pub fn group_edges(&self, row: usize) -> Option<(bool, bool)> {
        let group = (*self.row_groups.get(row)?)?;
        let first = row == 0 || self.row_groups[row - 1] != Some(group);
        let last = self.row_groups.get(row + 1).is_none_or(|&next| next != Some(group));
        Some((first, last))
    }

    /// The matching items' indices across the groups, by rank.
    pub fn matches(&self) -> &[usize] {
        &self.matches
    }

    /// The highlight's rank among the matches.
    pub fn highlight(&self) -> Option<usize> {
        self.nav.highlight
    }

    /// The highlighted item's index across the groups, if it is enabled.
    pub fn highlighted_item(&self) -> Option<usize> {
        let rank = self.nav.highlight.filter(|&rank| self.enabled[rank])?;
        Some(self.matches[rank])
    }

    /// The row of the match ranked `rank`: what to scroll into view.
    pub fn row_of(&self, rank: usize) -> Option<usize> {
        self.rows.iter().position(|row| matches!(row, CommandRow::Item { rank: r, .. } if *r == rank))
    }

    /// The highlighted row, to scroll into view.
    pub fn highlighted_row(&self) -> Option<usize> {
        self.row_of(self.nav.highlight?)
    }

    /// Where the scroll goes once these rows replace a list's:
    /// `keep_found` says whether the owner named an item to keep and the
    /// new groups have it. Then the user keeps their place, and the
    /// highlighted row is revealed; otherwise the list starts at the top.
    pub fn scroll_after(&self, keep_found: bool) -> Scroll {
        if keep_found { Scroll::Keep { reveal: self.highlighted_row() } } else { Scroll::Top }
    }

    /// Highlights the match ranked `rank`, as the pointer does. Returns
    /// whether that changed anything.
    pub fn set_highlight(&mut self, rank: usize) -> bool {
        if rank >= self.matches.len() || !self.enabled[rank] || self.nav.highlight == Some(rank) {
            return false;
        }
        self.nav.highlight = Some(rank);
        true
    }

    /// Moves the highlight with `step`; returns the row to scroll into view.
    fn step(&mut self, step: impl FnOnce(&mut ListNav, &dyn Fn(usize) -> bool) -> Option<usize>) -> Option<usize> {
        let enabled = &self.enabled;
        let rank = step(&mut self.nav, &|rank| enabled[rank])?;
        self.row_of(rank)
    }

    /// Highlights the previous enabled match, round the top.
    pub fn up(&mut self) -> Option<usize> {
        self.step(|nav, enabled| nav.prev(enabled))
    }

    /// Highlights the next enabled match, round the bottom.
    pub fn down(&mut self) -> Option<usize> {
        self.step(|nav, enabled| nav.next(enabled))
    }

    pub fn first(&mut self) -> Option<usize> {
        self.step(|nav, enabled| nav.first(enabled))
    }

    pub fn last(&mut self) -> Option<usize> {
        self.step(|nav, enabled| nav.last(enabled))
    }
}

// ---- entity ------------------------------------------------------------------

/// What a command list tells its owner.
#[derive(Clone, Debug)]
pub enum CommandEvent {
    /// Enter, or a click, on the item with this index across the groups.
    Confirmed(usize),
    /// Escape.
    Cancelled,
    /// The menu of the item with this index across the groups was asked
    /// for (G24), in a list whose owner takes item menus
    /// ([`Command::set_item_menus`]): the owner opens its
    /// [`ContextMenu`](crate::components::context_menu::ContextMenu) for
    /// that item, or nothing.
    ItemMenu { item: usize, via: ItemMenuVia },
}

/// How an item's menu was asked for (G24).
#[derive(Clone, Debug)]
pub enum ItemMenuVia {
    /// A secondary press on the item, for a context menu opened on it
    /// ([`ContextMenu::open_on_press`]), whose release ends the gesture.
    ///
    /// [`ContextMenu::open_on_press`]: crate::components::context_menu::ContextMenu::open_on_press
    Press(MouseDownEvent),
    /// Shift-F10 on the highlighted item ([`ListItemMenu`]), or assistive
    /// technology's context-menu request on an item: the item's bounds as
    /// last laid out, in window coordinates, for a menu at their bottom
    /// left (`None` before the item was first drawn).
    Key(Option<Bounds<Pixels>>),
}

impl ItemMenuVia {
    /// Where a menu opened from this goes: at the pointer for a press,
    /// below the item's start for a key (the window's corner before the
    /// item was drawn).
    pub fn at(&self) -> Point<Pixels> {
        match self {
            ItemMenuVia::Press(event) => event.position,
            ItemMenuVia::Key(bounds) => bounds.map_or_else(Point::default, |bounds| bounds.bottom_left()),
        }
    }
}

/// The filter's node: cmdk's `combobox` input, named by the owner, its
/// value the query, expanded while rows show.
pub fn command_input_semantics(name: Option<&SharedString>, query: &str, placeholder: &str, shown: bool) -> Semantics {
    let placeholder = Some(SharedString::from(placeholder.to_string())).filter(|placeholder| !placeholder.is_empty());
    Semantics::new(Role::ComboBox)
        .maybe_name(name.cloned())
        .text(SharedString::from(query.to_string()), placeholder)
        .expanded(shown)
}

/// The default placeholder, shadcn's.
const PLACEHOLDER: &str = "Type a command or search…";

/// The default empty message, shadcn's.
const EMPTY_MESSAGE: &str = "No results found.";

/// How far past the visible rows the list measures, so the first frame of
/// an opening list (measured within this before it has bounds) is as tall
/// as its cap at the 16px root size.
const LIST_OVERDRAW: Pixels = px(600.);

/// A command list. The owner keeps the entity, renders it and subscribes to
/// [`CommandEvent`]. Focus is the filter input's.
pub struct Command {
    groups: Vec<CommandGroup>,
    filter: Entity<TextInput>,
    rows: CommandRows,
    list: ListState,
    /// A row to scroll into view once the list has measured its rows, which
    /// is after the next paint of a replaced list.
    reveal_pending: Option<usize>,
    empty_message: SharedString,
    /// How the owner names the item rows as hit targets.
    targets: Option<CommandTargets>,
    /// Whether the owner takes item menus (G24): a secondary press or
    /// shift-F10 on an item tells it ([`CommandEvent::ItemMenu`]).
    item_menus: bool,
    /// Each drawn item's bounds as last laid out, by its rank among the
    /// matches, for a menu asked for by a key.
    item_bounds: Rc<RefCell<HashMap<usize, Bounds<Pixels>>>>,
    _filter_changes: Subscription,
}

/// How an owner names a command list's item rows as hit targets
/// (`primitives::hit_targets`, test instrumentation: nothing drawn
/// changes): by the item's rank among the matches, as the highlight counts
/// ([`CommandRows::highlight`]), headings and separators not counted.
pub type CommandTargets = Rc<dyn Fn(usize) -> SharedString + 'static>;

impl EventEmitter<CommandEvent> for Command {}

impl Focusable for Command {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.filter.read(cx).focus_handle(cx)
    }
}

impl Command {
    pub fn new(groups: Vec<CommandGroup>, cx: &mut Context<Self>) -> Self {
        // The command's own element carries the filter's node, a combobox
        // around the list, so the highlighted option can be the focused
        // node's active descendant ([`InputNode::Host`]).
        let filter = cx.new(|cx| TextInput::new("", cx).with_placeholder(PLACEHOLDER).hosted());
        let subscription = cx.subscribe(&filter, |this, _, _: &TextInputEvent, cx| this.refilter(cx));
        let rows = CommandRows::build(&groups, "", None);
        let list = ListState::new(rows.len(), ListAlignment::Top, LIST_OVERDRAW).measure_all();
        Self {
            groups,
            filter,
            rows,
            list,
            reveal_pending: None,
            empty_message: EMPTY_MESSAGE.into(),
            targets: None,
            item_menus: false,
            item_bounds: Rc::default(),
            _filter_changes: subscription,
        }
    }

    /// Whether the owner takes item menus (gap G24, OpenSpec change
    /// `agents-air-session-management`): a secondary press on an enabled
    /// item, shift-F10 on the highlighted one ([`ListItemMenu`]) or
    /// assistive technology's context-menu request on one emits
    /// [`CommandEvent::ItemMenu`], and the owner opens a
    /// [`ContextMenu`](crate::components::context_menu::ContextMenu) for
    /// it. Off by default: a list without menus ignores all three.
    pub fn set_item_menus(&mut self, on: bool) {
        self.item_menus = on;
    }

    /// Records each item row drawn, as a hit target, under the name `name`
    /// gives its rank among the matches ([`CommandTargets`]). Without it,
    /// no row is recorded.
    pub fn set_hit_targets(&mut self, name: impl Fn(usize) -> SharedString + 'static) {
        self.targets = Some(Rc::new(name));
    }

    /// The filter input's placeholder.
    pub fn with_placeholder(self, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        let placeholder = placeholder.into();
        self.filter.update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        self
    }

    /// What assistive technology calls the filter (the combobox) and its
    /// list.
    pub fn with_name(self, name: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        let name = name.into();
        self.filter.update(cx, |input, cx| input.set_name(name, cx));
        self
    }

    /// [`Command::with_name`], for an owner that names it later.
    pub fn set_name(&mut self, name: impl Into<SharedString>, cx: &mut Context<Self>) {
        let name = name.into();
        self.filter.update(cx, |input, cx| input.set_name(name, cx));
    }

    /// The message shown when nothing matches.
    pub fn with_empty_message(mut self, message: impl Into<SharedString>) -> Self {
        self.empty_message = message.into();
        self
    }

    /// Changes the message shown when nothing matches, as an app swaps
    /// cmdk's `<Command.Empty>` children; `None` goes back to shadcn's.
    pub fn set_empty_message(&mut self, message: Option<SharedString>, cx: &mut Context<Self>) {
        self.empty_message = message.unwrap_or_else(|| EMPTY_MESSAGE.into());
        cx.notify();
    }

    pub fn groups(&self) -> &[CommandGroup] {
        &self.groups
    }

    /// The item at `ix` across the groups, in declaration order: what
    /// [`CommandEvent::Confirmed`] names.
    pub fn item(&self, ix: usize) -> Option<&CommandItem> {
        self.groups.iter().flat_map(|group| &group.items).nth(ix)
    }

    /// Replaces the groups and filters them by the current query, which is
    /// left as it is.
    ///
    /// With `keep: None` the first enabled match is highlighted and the list
    /// starts at the top, as for a change to the filter. With `keep` naming
    /// an item of the new groups by its key ([`item_keyed`]), that item
    /// stays highlighted when it matches the query and is enabled
    /// (otherwise the first enabled match is), and the list keeps its
    /// scroll offset, only moving as far as the highlighted row needs to be
    /// in view ([`CommandRows::scroll_after`]); a key the new groups don't
    /// have is as `None`. An owner that refreshes a list the user is moving
    /// through uses it to keep their place.
    pub fn set_groups(&mut self, groups: Vec<CommandGroup>, keep: Option<ItemKey>, cx: &mut Context<Self>) {
        self.groups = groups;
        let keep = keep.and_then(|key| item_keyed(&self.groups, &key));
        let offset = self.list.logical_scroll_top();
        self.rebuild(keep, cx);
        match self.rows.scroll_after(keep.is_some()) {
            // `rebuild`'s `reset` has scrolled to the top.
            Scroll::Top => {}
            Scroll::Keep { reveal } => {
                // `reset` scrolls to the top and forgets every row's height,
                // so the offset goes back now and the reveal waits for a
                // layout that measures the rows (`render`).
                self.list.scroll_to(offset);
                self.reveal_pending = reveal;
            }
        }
    }

    /// The filter input, for an owner that reads its text or feeds it.
    pub fn filter_input(&self) -> &Entity<TextInput> {
        &self.filter
    }

    pub fn query(&self, cx: &App) -> String {
        self.filter.read(cx).text().to_string()
    }

    /// Sets the filter from the owner, as typing would.
    pub fn set_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.filter.update(cx, |input, cx| input.set_text(query, cx));
        self.refilter(cx);
    }

    /// The filtered rows and the highlight.
    pub fn rows(&self) -> &CommandRows {
        &self.rows
    }

    /// The highlighted item's index across the groups.
    pub fn highlighted(&self) -> Option<usize> {
        self.rows.highlighted_item()
    }

    /// Rebuilds the rows for the current query: the first match is
    /// highlighted and the list starts at the top.
    fn refilter(&mut self, cx: &mut Context<Self>) {
        self.rebuild(None, cx);
    }

    /// Rebuilds the rows for the current query, highlighting `keep` if it
    /// matches and is enabled.
    fn rebuild(&mut self, keep: Option<usize>, cx: &mut Context<Self>) {
        let query = self.filter.read(cx).text().to_string();
        self.rows = CommandRows::build(&self.groups, &query, keep);
        self.item_bounds.borrow_mut().clear();
        self.list.reset(self.rows.len());
        self.reveal_pending = None;
        cx.notify();
    }

    fn reveal(&mut self, row: Option<usize>, cx: &mut Context<Self>) {
        if let Some(row) = row {
            self.list.scroll_to_reveal_item(row);
        }
        cx.notify();
    }

    fn up(&mut self, _: &ListUp, _: &mut Window, cx: &mut Context<Self>) {
        let row = self.rows.up();
        self.reveal(row, cx);
    }

    fn down(&mut self, _: &ListDown, _: &mut Window, cx: &mut Context<Self>) {
        let row = self.rows.down();
        self.reveal(row, cx);
    }

    fn first(&mut self, _: &ListFirst, _: &mut Window, cx: &mut Context<Self>) {
        let row = self.rows.first();
        self.reveal(row, cx);
    }

    fn last(&mut self, _: &ListLast, _: &mut Window, cx: &mut Context<Self>) {
        let row = self.rows.last();
        self.reveal(row, cx);
    }

    fn confirm(&mut self, _: &ListConfirm, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = self.rows.highlighted_item() {
            cx.emit(CommandEvent::Confirmed(item));
        }
    }

    fn cancel(&mut self, _: &Dismiss, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(CommandEvent::Cancelled);
    }

    /// Shift-F10: the highlighted item's menu, below it, in a list that
    /// takes item menus.
    fn item_menu(&mut self, _: &ListItemMenu, window: &mut Window, cx: &mut Context<Self>) {
        if !self.item_menus {
            cx.propagate();
            return;
        }
        let (Some(item), Some(rank)) = (self.rows.highlighted_item(), self.rows.highlight()) else { return };
        set_modality(window, Modality::Keyboard, cx);
        let bounds = self.item_bounds.borrow().get(&rank).copied();
        cx.emit(CommandEvent::ItemMenu { item, via: ItemMenuVia::Key(bounds) });
    }

    /// The pointer over the match ranked `rank` highlights it.
    fn hover(&mut self, rank: usize, cx: &mut Context<Self>) {
        if self.rows.set_highlight(rank) {
            cx.notify();
        }
    }

    /// One row of the list, built when the list lays it out, inside its
    /// group's padding ([`command_row_insets`]). gpui's list lays each row
    /// out on its own at the list's width and ignores the list's horizontal
    /// padding, so the row brings the group's, and fills the width between
    /// (a flex row laid out alone would shrink to its content).
    ///
    /// A separator is in no group and takes no padding: CommandSeparator's
    /// `-mx-1 h-px bg-border` spans the list past the groups' `p-1`, and the
    /// groups beside it bring the space above and below.
    fn render_row(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(CommandRow::Separator(_)) = self.rows.rows().get(row) {
            let style = command_style(&cx.ui_theme());
            return div().w_full().h(COMMAND_SEPARATOR_HEIGHT).bg(style.separator).into_any_element();
        }
        let Some((first, last)) = self.rows.group_edges(row) else {
            // The list asks for a row the filter has since removed.
            return div().into_any_element();
        };
        let insets = command_row_insets(first, last);
        // An item's bounds, kept for a menu asked for by a key.
        let rank = match self.rows.rows().get(row) {
            Some(CommandRow::Item { rank, .. }) if self.item_menus => Some(*rank),
            Some(CommandRow::Item { .. } | CommandRow::Heading(_) | CommandRow::Separator(_)) | None => None,
        };
        let item_bounds = self.item_bounds.clone();
        div()
            .w_full()
            .px(insets.x)
            .pt(insets.top)
            .pb(insets.bottom)
            .when_some(rank, |d, rank| {
                d.on_children_prepainted(move |laid_out, _, _| {
                    if let Some(bounds) = laid_out.first() {
                        item_bounds.borrow_mut().insert(rank, *bounds);
                    }
                })
            })
            .child(self.render_row_content(row, window, cx))
            .into_any_element()
    }

    /// A row's heading or item, filling the group's inner width.
    fn render_row_content(&mut self, row: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let style = command_style(&cx.ui_theme());
        match self.rows.rows().get(row) {
            // `render_row` draws separators.
            None | Some(CommandRow::Separator(_)) => div().into_any_element(),
            // CommandGroup's heading: px-2 py-1.5 text-xs font-medium
            // text-muted-foreground.
            Some(CommandRow::Heading(group)) => div()
                .w_full()
                .px_2()
                .py_1p5()
                .text_size(rems(0.75))
                .font_weight(FontWeight::MEDIUM)
                .text_color(style.muted)
                .whitespace_nowrap()
                .truncate()
                .children(self.groups.get(*group).and_then(|group| group.heading.clone()))
                .into_any_element(),
            // CommandItem: flex items-center gap-2 rounded-sm px-2 py-1.5
            // text-sm, data-[selected=true]:bg-accent
            // data-[selected=true]:text-accent-foreground,
            // data-[disabled=true]:opacity-50; CommandShortcut ml-auto
            // text-xs text-muted-foreground.
            Some(CommandRow::Item { item: item_ix, rank }) => {
                let (item_ix, rank) = (*item_ix, *rank);
                let Some(item) = self.item(item_ix) else {
                    return div().into_any_element();
                };
                let highlighted = self.rows.highlight() == Some(rank);
                let (disabled, checked) = (item.disabled, item.checked);
                let (label, detail, shortcut) = (item.label.clone(), item.detail.clone(), item.shortcut.clone());
                // Keyed by the item, so its node outlives a change of the
                // filter; at its place among the matches.
                let semantics = option_semantics(&label, highlighted, rank, self.rows.matches().len());
                div()
                    .id(option_id(&item.key))
                    .semantics(&semantics)
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1p5()
                    .rounded(style.item_radius)
                    .text_size(rems(0.875))
                    .whitespace_nowrap()
                    .when(highlighted, |d| d.bg(style.highlight).text_color(style.highlight_foreground))
                    // A press keeps focus in the filter, rather than letting
                    // it bubble to an ancestor that tracks focus.
                    .when(disabled, |d| inert_press(d.opacity(DISABLED_OPACITY)))
                    .when(!disabled, |d| {
                        d.on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| this.hover(rank, cx)))
                            // A press is pointer input, so whatever a host
                            // gives focus back to after the confirmation
                            // shows no ring.
                            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                set_modality(window, Modality::Pointer, cx);
                                window.prevent_default();
                            })
                            .on_click(cx.listener(move |_, _, _, cx| cx.emit(CommandEvent::Confirmed(item_ix))))
                    })
                    // G24: the item's menu, by a secondary press (the item
                    // highlighted, as the pointer over it already has it)
                    // or assistive technology's request.
                    .when(!disabled && self.item_menus, |d| {
                        let this = cx.entity().downgrade();
                        let item_bounds = self.item_bounds.clone();
                        d.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                set_modality(window, Modality::Pointer, cx);
                                window.prevent_default();
                                cx.stop_propagation();
                                this.rows.set_highlight(rank);
                                cx.emit(CommandEvent::ItemMenu { item: item_ix, via: ItemMenuVia::Press(event.clone()) });
                                cx.notify();
                            }),
                        )
                        .on_assistive(Assistive::ShowContextMenu, move |window, cx| {
                            set_modality(window, Modality::Keyboard, cx);
                            let bounds = item_bounds.borrow().get(&rank).copied();
                            this.update(cx, |this, cx| {
                                this.rows.set_highlight(rank);
                                cx.emit(CommandEvent::ItemMenu { item: item_ix, via: ItemMenuVia::Key(bounds) });
                                cx.notify();
                            })
                            .ok();
                        })
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(label))
                            .children(detail.map(|detail| {
                                div().text_size(rems(0.75)).text_color(style.muted).truncate().child(detail)
                            })),
                    )
                    .children(shortcut.map(|shortcut| {
                        div().flex_none().ml_auto().text_size(rems(0.75)).text_color(style.muted).child(shortcut)
                    }))
                    // The combobox's `<Check className="ml-auto" />`.
                    .when(checked, |d| d.child(div().flex_none().ml_auto().child(Icon::Check.size(rems(1.)))))
                    .maybe_hit_target(self.targets.as_ref().map(|name| name(rank)))
            }
        }
    }
}

impl Render for Command {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = command_style(&cx.ui_theme());
        let empty = self.rows.is_empty();
        if let Some(row) = self.reveal_pending.take() {
            // The rows are measured by this frame's paint; the reveal then
            // leaves the offset alone if the row is in view.
            let this = cx.entity();
            window.on_next_frame(move |_, cx| {
                this.update(cx, |this, cx| {
                    this.list.scroll_to_reveal_item(row);
                    cx.notify();
                });
            });
        }
        // CommandList: max-h-[300px] overflow-y-auto. Each row carries its
        // group's p-1 (`render_row`). The list sizes itself to its rows up
        // to the cap.
        //
        // The cap is also on a plain wrapper: gpui's list is a scroll
        // container, and taffy counts a scroll container at its uncapped
        // content height when it sizes a column from its content
        // (`determine_container_main_size`), so with the cap on the list
        // alone a long list stretched whatever holds it (a dialog) to every
        // row's height, far past the window. A wrapper that doesn't scroll
        // contributes its capped height.
        let (filter, filter_focus) = {
            let input = self.filter.read(cx);
            (command_input_semantics(input.name(), input.text(), input.placeholder(), !empty), input.focus_handle(cx))
        };
        let list_name = filter.name.clone();
        let rows = (!empty).then(|| {
            div()
                .id("ui-command-list")
                .semantics(&Semantics::new(Role::ListBox).maybe_name(list_name))
                .flex()
                .flex_col()
                .w_full()
                .max_h(COMMAND_LIST_MAX_HEIGHT)
                .child(
                list(self.list.clone(), cx.processor(Self::render_row))
                    .w_full()
                    .with_sizing_behavior(ListSizingBehavior::Infer)
                    .max_h(COMMAND_LIST_MAX_HEIGHT),
            )
        });

        // Command: bg-popover text-popover-foreground flex flex-col
        // overflow-hidden rounded-md. CommandInput: flex h-9 items-center
        // gap-2 border-b px-3, a size-4 search glass at opacity-50, the
        // input text-sm. CommandEmpty: py-6 text-center text-sm.
        div()
            .key_context("UiCommand")
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::item_menu))
            .flex()
            .flex_col()
            .w_full()
            .overflow_hidden()
            .rounded(style.radius)
            .bg(style.background)
            .text_color(style.foreground)
            .child(
                // The filter's node: this element tracks the filter's focus
                // handle too (the input, inside it, stays the key target),
                // so the list is inside the focused node.
                div()
                    .id("ui-command-input")
                    .semantics(&filter)
                    .track_focus(&filter_focus)
                    .key_context("UiList")
                    .on_action(cx.listener(Self::up))
                    .on_action(cx.listener(Self::down))
                    .on_action(cx.listener(Self::first))
                    .on_action(cx.listener(Self::last))
                    .on_action(cx.listener(Self::confirm))
                    .flex()
                    .flex_col()
                    .w_full()
                    .child(
                        div()
                            .flex()
                            .h_9()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .border_b_1()
                            .border_color(style.border)
                            .child(div().flex_none().opacity(MUTED_ICON_OPACITY).child(Icon::Search.size(rems(1.))))
                            .child(div().flex_1().min_w_0().text_size(rems(0.875)).child(self.filter.clone())),
                    )
                    .children(rows)
                    .when(empty, |d| {
                        d.child(
                            div()
                                .py_6()
                                .text_center()
                                .text_size(rems(0.875))
                                .child(self.empty_message.clone()),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CommandRow::{Heading, Item, Separator};

    fn groups() -> Vec<CommandGroup> {
        vec![
            CommandGroup::new("Tabs", ["New Tab", "Close Tab"]),
            CommandGroup::new("Panes", ["Split Right", "Split Down"]),
            CommandGroup::unnamed(["Reload Config"]),
        ]
    }

    /// A window drawing a command list, its owner clearing the records.
    struct Host {
        command: Entity<Command>,
    }

    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            crate::primitives::hit_targets::clear_hit_targets(window, cx);
            div().w(px(400.)).child(self.command.clone())
        }
    }

    /// Each item row drawn is recorded under the owner's name for its rank
    /// among the matches (what the highlight counts), headings not
    /// counted; a pointer over a record highlights that rank. A list its
    /// owner doesn't name records nothing.
    #[test]
    fn item_rows_are_named_by_their_rank_among_the_matches() {
        use crate::primitives::hit_targets::{enable_hit_targets, hit_targets};
        for named in [true, false] {
            let mut app = crate::test_support::app();
            app.update(enable_hit_targets);
            let command = app.new(|cx| {
                let mut command = Command::new(groups(), cx);
                if named {
                    command.set_hit_targets(|rank| format!("palette-row:{rank}").into());
                }
                // Split Right and Split Down: items 2 and 3, ranks 0 and 1.
                command.set_query("split", cx);
                command
            });
            let held = command.clone();
            let (_, cx) = app.add_window_view(move |_, _| Host { command: held });
            cx.run_until_parked();
            let records = cx.update(|window, cx| hit_targets(window, cx));
            if !named {
                assert!(records.is_empty(), "{records:?}");
                continue;
            }
            let names: Vec<&str> = records.iter().map(|r| r.name.as_ref()).collect();
            assert_eq!(names, ["palette-row:0", "palette-row:1"]);
            assert_eq!(cx.update(|_, cx| command.read(cx).rows().highlight()), Some(0));
            cx.simulate_mouse_move(records[1].bounds.center(), None, gpui::Modifiers::none());
            cx.run_until_parked();
            let highlight = cx.update(|_, cx| (command.read(cx).rows().highlight(), command.read(cx).highlighted()));
            assert_eq!(highlight, (Some(1), Some(3)));
        }
    }

    /// G24: in a list whose owner takes item menus, a right press on an
    /// item highlights it and asks for its menu at the pointer, and
    /// shift-F10 asks for the highlighted item's menu below it, with its
    /// bounds as drawn. A list without item menus asks nothing.
    #[test]
    fn a_right_press_or_shift_f10_asks_for_an_items_menu_only_when_menus_are_taken() {
        use crate::primitives::hit_targets::{enable_hit_targets, hit_targets};
        for menus in [true, false] {
            let mut app = crate::test_support::app();
            app.update(enable_hit_targets);
            let command = app.new(|cx| {
                let mut command = Command::new(groups(), cx);
                command.set_hit_targets(|rank| format!("row:{rank}").into());
                command.set_item_menus(menus);
                command
            });
            let asked: Rc<RefCell<Vec<CommandEvent>>> = Rc::default();
            let (held, log) = (command.clone(), asked.clone());
            let (_, cx) = app.add_window_view(move |window, cx| {
                cx.subscribe(&held, move |_, _, event: &CommandEvent, _| log.borrow_mut().push(event.clone())).detach();
                window.focus(&held.read(cx).focus_handle(cx), cx);
                Host { command: held }
            });
            cx.run_until_parked();
            let records = cx.update(|window, cx| hit_targets(window, cx));
            // Rank 2 is Split Right, item 2.
            let row = records.iter().find(|r| r.name.as_ref() == "row:2").expect("Split Right drawn").bounds;
            cx.simulate_mouse_down(row.center(), MouseButton::Right, gpui::Modifiers::none());
            cx.run_until_parked();
            if !menus {
                cx.simulate_keystrokes("shift-f10");
                assert!(asked.borrow().is_empty(), "{:?}", asked.borrow());
                continue;
            }
            assert_eq!(cx.update(|_, cx| command.read(cx).highlighted()), Some(2), "the press highlights it");
            let pressed = asked.borrow_mut().pop();
            match pressed {
                Some(CommandEvent::ItemMenu { item: 2, via: ItemMenuVia::Press(event) }) => {
                    assert_eq!(event.position, row.center());
                }
                other => panic!("the right press asked {other:?}"),
            }
            cx.simulate_keystrokes("down shift-f10");
            let keyed = asked.borrow_mut().pop();
            let Some(CommandEvent::ItemMenu { item: 3, via: via @ ItemMenuVia::Key(Some(_)) }) = keyed else {
                panic!("shift-f10 asked {keyed:?}");
            };
            let below = records.iter().find(|r| r.name.as_ref() == "row:3").expect("Split Down drawn").bounds;
            assert_eq!(via.at().y, below.bottom(), "below the item");
        }
    }

    /// The spec's scenario: `spr` leaves `Split Right` alone, highlighted.
    #[test]
    fn filtering_hides_empty_groups_and_highlights_the_first_match() {
        let rows = CommandRows::build(&groups(), "spr", None);
        // The Tabs group and the unnamed one have no match, so no heading
        // and no item of theirs is listed.
        assert_eq!(rows.rows(), [Heading(1), Item { item: 2, rank: 0 }]);
        assert_eq!(rows.matches(), [2]);
        assert_eq!(rows.highlight(), Some(0));
        assert_eq!(rows.highlighted_item(), Some(2));
        assert_eq!(rows.highlighted_row(), Some(1));
        assert!(!rows.is_empty());
        assert_eq!(rows.len(), 2);
        // The plain scenario, with no headings at all.
        let plain = [CommandGroup::unnamed(["Split Right", "Close Tab"])];
        let rows = CommandRows::build(&plain, "spr", None);
        assert_eq!(rows.rows(), [Item { item: 0, rank: 0 }]);
        assert_eq!(rows.highlighted_item(), Some(0));
    }

    /// No filter lists everything in order, headings where groups have
    /// them, with the first item highlighted.
    #[test]
    fn an_empty_query_lists_everything() {
        let rows = CommandRows::build(&groups(), "", None);
        assert_eq!(
            rows.rows(),
            [
                Heading(0),
                Item { item: 0, rank: 0 },
                Item { item: 1, rank: 1 },
                Heading(1),
                Item { item: 2, rank: 2 },
                Item { item: 3, rank: 3 },
                Item { item: 4, rank: 4 },
            ]
        );
        assert_eq!(rows.matches(), [0, 1, 2, 3, 4]);
        assert_eq!(rows.highlight(), Some(0));
        // A match in several groups keeps each group's heading.
        let rows = CommandRows::build(&groups(), "ta", None);
        assert_eq!(rows.rows(), [Heading(0), Item { item: 0, rank: 0 }, Item { item: 1, rank: 1 }]);
    }

    /// Each row knows whether it opens or closes its group, headings
    /// counted, so the group's padding goes above its first row and below
    /// its last; a filtered group's edges are its listed rows.
    #[test]
    fn rows_know_their_groups_edges() {
        let rows = CommandRows::build(&groups(), "", None);
        // Heading(0), New Tab, Close Tab, Heading(1), Split Right, Split Down, Reload Config.
        let edges: Vec<_> = (0..rows.len()).map(|row| rows.group_edges(row)).collect();
        assert_eq!(
            edges,
            [
                Some((true, false)),
                Some((false, false)),
                Some((false, true)),
                Some((true, false)),
                Some((false, false)),
                Some((false, true)),
                // The unnamed group's one item is both.
                Some((true, true)),
            ]
        );
        assert_eq!(rows.group_edges(7), None);
        // Filtered: Tabs keeps its heading and Close Tab, which is now last.
        let rows = CommandRows::build(&groups(), "clo", None);
        assert_eq!(rows.rows(), [Heading(0), Item { item: 1, rank: 0 }]);
        assert_eq!(rows.group_edges(0), Some((true, false)));
        assert_eq!(rows.group_edges(1), Some((false, true)));
        assert_eq!(CommandRows::default().group_edges(0), None);
    }

    /// The spec's scenario: nothing matches, so no heading shows and the
    /// empty message does.
    #[test]
    fn nothing_matches() {
        let rows = CommandRows::build(&groups(), "zzz", None);
        assert!(rows.is_empty());
        assert!(rows.rows().is_empty());
        assert_eq!(rows.highlight(), None);
        assert_eq!(rows.highlighted_item(), None);
        assert_eq!(rows.highlighted_row(), None);
        // Moving goes nowhere.
        let mut rows = rows;
        assert_eq!(rows.down(), None);
        assert_eq!(rows.up(), None);
        assert_eq!(CommandRows::default(), CommandRows::build(&[], "", None));
    }

    /// The spec's scenario: down from the last item highlights the first.
    /// Each move returns the row to scroll into view, headings counted.
    #[test]
    fn navigation_wraps_over_the_matches_and_names_their_rows() {
        let mut rows = CommandRows::build(&groups(), "", None);
        assert_eq!(rows.last(), Some(6));
        assert_eq!(rows.highlighted_item(), Some(4));
        assert_eq!(rows.down(), Some(1));
        assert_eq!(rows.highlight(), Some(0));
        assert_eq!(rows.up(), Some(6));
        assert_eq!(rows.up(), Some(5));
        assert_eq!(rows.highlighted_item(), Some(3));
        // Over a heading: item 1 (row 2) down to item 2 (row 4).
        assert_eq!(rows.first(), Some(1));
        assert_eq!(rows.down(), Some(2));
        assert_eq!(rows.down(), Some(4));
        assert_eq!(rows.row_of(2), Some(4));
        assert_eq!(rows.row_of(9), None);
    }

    /// The pointer highlights an enabled match, and reports a change only
    /// when it is one; disabled items are skipped by the keys and the
    /// pointer, and are never confirmed.
    #[test]
    fn disabled_items_are_skipped() {
        let groups = [CommandGroup::unnamed([
            CommandItem::new("Attach").disabled(true),
            CommandItem::new("Detach"),
            CommandItem::new("Kill").disabled(true),
            CommandItem::new("Rename"),
        ])];
        let mut rows = CommandRows::build(&groups, "", None);
        // The first enabled match is highlighted, not the first match.
        assert_eq!(rows.highlight(), Some(1));
        assert_eq!(rows.down(), Some(3));
        assert_eq!(rows.down(), Some(1));
        assert_eq!(rows.last(), Some(3));
        assert_eq!(rows.first(), Some(1));
        assert!(rows.set_highlight(3));
        assert!(!rows.set_highlight(3));
        assert!(!rows.set_highlight(2));
        assert!(!rows.set_highlight(7));
        assert_eq!(rows.highlighted_item(), Some(3));
        // All disabled: nothing is highlighted.
        let all = [CommandGroup::unnamed([CommandItem::new("Attach").disabled(true)])];
        let rows = CommandRows::build(&all, "", None);
        assert_eq!(rows.highlight(), None);
        assert!(!rows.is_empty());
    }

    /// `groups()` with a separator above Panes and above the unnamed group,
    /// as shadcn writes `<CommandSeparator />` between groups.
    fn separated() -> Vec<CommandGroup> {
        let mut groups = groups();
        groups[1].separator = true;
        groups[2].separator = true;
        groups
    }

    /// The spec's scenario: with no filter, a separator sits between Tabs'
    /// last row and Panes' heading, and another above the unnamed group.
    #[test]
    fn separators_list_between_groups() {
        let rows = CommandRows::build(&separated(), "", None);
        assert_eq!(
            rows.rows(),
            [
                Heading(0),
                Item { item: 0, rank: 0 },
                Item { item: 1, rank: 1 },
                Separator(1),
                Heading(1),
                Item { item: 2, rank: 2 },
                Item { item: 3, rank: 3 },
                Separator(2),
                Item { item: 4, rank: 4 },
            ]
        );
        // Separators are rows, not matches.
        assert_eq!(rows.matches(), [0, 1, 2, 3, 4]);
        assert_eq!(rows.len(), 9);
        // A separator belongs to no group, so the groups beside it keep
        // their padding at that edge: Close Tab is Tabs' last row, the Panes
        // heading its first.
        let edges: Vec<_> = (0..rows.len()).map(|row| rows.group_edges(row)).collect();
        assert_eq!(
            edges,
            [
                Some((true, false)),
                Some((false, false)),
                Some((false, true)),
                None,
                Some((true, false)),
                Some((false, false)),
                Some((false, true)),
                None,
                Some((true, true)),
            ]
        );
        // Without the flags, nothing changes from before.
        assert!(!CommandRows::build(&groups(), "", None).rows().iter().any(|row| matches!(row, Separator(_))));
    }

    /// The spec's scenario: a separator shows only while the groups on both
    /// sides of it list items, so a filter that empties either hides it.
    #[test]
    fn separators_hide_beside_an_empty_group() {
        // Panes only: Tabs above its separator is gone, so the Panes heading
        // is first, and the unnamed group below the other is gone too.
        let rows = CommandRows::build(&separated(), "spr", None);
        assert_eq!(rows.rows(), [Heading(1), Item { item: 2, rank: 0 }]);
        assert_eq!(rows.highlighted_row(), Some(1));
        // Tabs and the unnamed group, but not Panes between them: both
        // separators are beside Panes, so neither shows.
        let rows = CommandRows::build(&separated(), "e", None);
        assert_eq!(
            rows.rows(),
            [Heading(0), Item { item: 0, rank: 0 }, Item { item: 1, rank: 1 }, Item { item: 4, rank: 2 }]
        );
        // Tabs and Panes: one separator, and none last.
        let rows = CommandRows::build(&separated(), "t", None);
        assert_eq!(
            rows.rows(),
            [
                Heading(0),
                Item { item: 0, rank: 0 },
                Item { item: 1, rank: 1 },
                Separator(1),
                Heading(1),
                Item { item: 2, rank: 2 },
                Item { item: 3, rank: 3 },
            ]
        );
        // The unnamed group alone: no separator first.
        let rows = CommandRows::build(&separated(), "rel", None);
        assert_eq!(rows.rows(), [Item { item: 4, rank: 0 }]);
        // Nothing matches: nothing, separators included, is listed.
        assert!(CommandRows::build(&separated(), "zzz", None).rows().is_empty());
        // A separator on the first group has nothing above it.
        let first = [CommandGroup::new("Tabs", ["New Tab"]).separator(true)];
        assert_eq!(CommandRows::build(&first, "", None).rows(), [Heading(0), Item { item: 0, rank: 0 }]);
        // A group with no items lists nothing, and neither does the
        // separator above it or the one below.
        let empty = [
            CommandGroup::new("Tabs", ["New Tab"]),
            CommandGroup::new("None", Vec::<CommandItem>::new()).separator(true),
            CommandGroup::unnamed(["Reload Config"]).separator(true),
        ];
        assert_eq!(
            CommandRows::build(&empty, "", None).rows(),
            [Heading(0), Item { item: 0, rank: 0 }, Item { item: 1, rank: 1 }]
        );
    }

    /// Over many filters of a list where every group has a separator, a
    /// separator is never first or last, never beside another, and always
    /// stands between rows of the group before it and the group it is
    /// above.
    #[test]
    fn separators_are_never_first_last_or_doubled() {
        let mut groups = vec![
            CommandGroup::new("Tabs", ["New Tab", "Close Tab"]),
            CommandGroup::new("Panes", ["Split Right", "Split Down"]),
            CommandGroup::unnamed(["Reload Config"]),
            CommandGroup::new("Sessions", ["Attach", "Detach"]),
            CommandGroup::new("Empty", Vec::<CommandItem>::new()),
            CommandGroup::new("Window", ["Close Window"]),
        ];
        for group in &mut groups {
            group.separator = true;
        }
        let group_of = |rows: &CommandRows, row: usize| match rows.rows()[row] {
            Heading(group) => Some(group),
            Item { item, .. } => {
                let mut first = 0;
                groups.iter().position(|group| {
                    first += group.items.len();
                    item < first
                })
            }
            Separator(_) => None,
        };
        let queries = ["", "e", "t", "s", "spr", "rel", "a", "c", "d", "w", "o", "zzz", "ta", "cl"];
        for query in queries {
            let rows = CommandRows::build(&groups, query, None);
            let list = rows.rows();
            for (row, kind) in list.iter().enumerate() {
                let Separator(group) = *kind else { continue };
                assert!(row > 0 && row + 1 < list.len(), "{query:?}: a separator at the end, {list:?}");
                assert_eq!(group_of(&rows, row - 1), Some(group - 1), "{query:?}: {list:?}");
                assert_eq!(group_of(&rows, row + 1), Some(group), "{query:?}: {list:?}");
            }
            // Every pair of adjacent listed groups has its separator.
            let separators = list.iter().filter(|row| matches!(row, Separator(_))).count();
            let listed: Vec<_> = (0..list.len()).filter_map(|row| group_of(&rows, row)).collect();
            let adjacent = listed.windows(2).filter(|pair| pair[1] == pair[0] + 1).count();
            assert_eq!(separators, adjacent, "{query:?}: {list:?}");
        }
    }

    /// The spec's scenario: up and down pass over separators, which the
    /// highlight never lands on and `row_of` never names.
    #[test]
    fn navigation_passes_over_separators() {
        let mut rows = CommandRows::build(&separated(), "", None);
        assert_eq!(rows.highlighted_row(), Some(1));
        // Close Tab (row 2), then over the separator and Panes' heading to
        // Split Right (row 5).
        assert_eq!(rows.down(), Some(2));
        assert_eq!(rows.down(), Some(5));
        assert_eq!(rows.highlighted_item(), Some(2));
        assert_eq!(rows.up(), Some(2));
        // Split Down (row 6), then over the second separator to Reload
        // Config (row 8), and round to New Tab.
        assert_eq!(rows.down(), Some(5));
        assert_eq!(rows.down(), Some(6));
        assert_eq!(rows.down(), Some(8));
        assert_eq!(rows.highlighted_item(), Some(4));
        assert_eq!(rows.down(), Some(1));
        assert_eq!(rows.up(), Some(8));
        assert_eq!(rows.last(), Some(8));
        assert_eq!(rows.first(), Some(1));
        for rank in 0..rows.matches().len() {
            let row = rows.row_of(rank).expect("every match has a row");
            assert!(matches!(rows.rows()[row], Item { rank: r, .. } if r == rank), "rank {rank} names row {row}");
        }
        // Disabled items beside a separator are skipped too.
        let groups = [
            CommandGroup::new("Tabs", [CommandItem::new("New Tab"), CommandItem::new("Close Tab").disabled(true)]),
            CommandGroup::new("Panes", [CommandItem::new("Split Right").disabled(true), CommandItem::new("Split Down")])
                .separator(true),
        ];
        let mut rows = CommandRows::build(&groups, "", None);
        assert_eq!(rows.rows()[3], Separator(1));
        assert_eq!(rows.down(), Some(6));
        assert_eq!(rows.highlighted_item(), Some(3));
        assert_eq!(rows.down(), Some(1));
    }

    /// The spec's "Items replaced": `beta` keeps the highlight when an item
    /// is inserted before it, whose index across the groups moves.
    #[test]
    fn a_named_item_keeps_the_highlight() {
        let old = [CommandGroup::unnamed(["alpha", "beta", "gamma"])];
        assert_eq!(CommandRows::build(&old, "", Some(1)).highlighted_item(), Some(1));
        let new = [CommandGroup::unnamed(["alpha", "beta", "delta", "gamma"])];
        let rows = CommandRows::build(&new, "", Some(1));
        assert_eq!(rows.highlighted_item(), Some(1));
        assert_eq!(rows.highlight(), Some(1));
        assert_eq!(rows.highlighted_row(), Some(1));
        // Naming nothing is the first match, as before.
        assert_eq!(CommandRows::build(&new, "", None).highlighted_item(), Some(0));
        // Across groups, under a filter: ranks count the matches only.
        let rows = CommandRows::build(&groups(), "p", Some(3));
        assert_eq!(rows.matches(), [2, 3]);
        assert_eq!(rows.highlighted_item(), Some(3));
        assert_eq!(rows.highlight(), Some(1));
    }

    /// The spec's "Named item filtered out", and the other ways a named item
    /// can't hold the highlight.
    #[test]
    fn a_named_item_that_cannot_be_highlighted_falls_back_to_the_first_match() {
        let items = [CommandGroup::unnamed(["alpha", "beta", "gamma", "omega"])];
        // `beta` doesn't match `ga`; `gamma` is the first that does.
        let rows = CommandRows::build(&items, "ga", Some(1));
        assert_eq!(rows.matches(), [2, 3]);
        assert_eq!(rows.highlighted_item(), Some(2));
        // Disabled.
        let disabled = [CommandGroup::new("a", [CommandItem::new("alpha"), CommandItem::new("beta").disabled(true)])];
        assert_eq!(CommandRows::build(&disabled, "", Some(1)).highlighted_item(), Some(0));
        // Past the end.
        assert_eq!(CommandRows::build(&items, "", Some(9)).highlighted_item(), Some(0));
        // Nothing enabled to fall back to.
        let none = [CommandGroup::unnamed([CommandItem::new("alpha").disabled(true)])];
        assert_eq!(CommandRows::build(&none, "", Some(0)).highlighted_item(), None);
    }

    /// b39 #2, #4: a replacement keeps the highlighted item by its key,
    /// wherever it moved, and an item with a key of its own is found by
    /// that key, not its label.
    #[test]
    fn a_kept_key_holds_the_highlight_across_a_replacement() {
        let key = ItemKey::from;
        let new = [
            CommandGroup::new("Tabs", ["New Tab", "alpha"]),
            CommandGroup::unnamed(["delta", "beta", "gamma"]),
        ];
        // `beta` was item 1; it is item 3 now.
        assert_eq!(item_keyed(&new, &key("beta")), Some(3));
        let rows = CommandRows::build(&new, "", item_keyed(&new, &key("beta")));
        assert_eq!(rows.highlighted_item(), Some(3));
        assert_eq!(rows.highlighted_row(), Some(4));
        // A key the new groups don't have keeps nothing.
        assert_eq!(item_keyed(&new, &key("omega")), None);
        // The first of two items with one key; a key of its own wins over
        // the label.
        let sessions = [CommandGroup::unnamed([
            CommandItem::new("bash").key("1"),
            CommandItem::new("bash").key("2"),
            CommandItem::new("2"),
        ])];
        assert_eq!(item_keyed(&sessions, &key("2")), Some(1));
        assert_eq!(item_keyed(&sessions, &key("bash")), None);
        let twice = [CommandGroup::unnamed(["bash", "bash"])];
        assert_eq!(item_keyed(&twice, &key("bash")), Some(0));
    }

    /// b39 #2: the scroll after a replacement. Nothing kept starts at the
    /// top; a kept item keeps the offset and reveals the highlighted row,
    /// or no row when nothing could be highlighted.
    #[test]
    fn the_scroll_after_a_replacement() {
        let rows = CommandRows::build(&groups(), "", Some(3));
        assert_eq!(rows.scroll_after(false), Scroll::Top);
        assert_eq!(rows.scroll_after(true), Scroll::Keep { reveal: Some(5) });
        // Kept but filtered out: the first match is highlighted and revealed.
        let rows = CommandRows::build(&groups(), "spr", Some(3));
        assert_eq!(rows.scroll_after(true), Scroll::Keep { reveal: Some(1) });
        // Nothing enabled to highlight, or nothing listed.
        let none = [CommandGroup::unnamed([CommandItem::new("alpha").disabled(true)])];
        assert_eq!(CommandRows::build(&none, "", Some(0)).scroll_after(true), Scroll::Keep { reveal: None });
        assert_eq!(CommandRows::build(&groups(), "zzz", None).scroll_after(true), Scroll::Keep { reveal: None });
        assert_eq!(CommandRows::build(&groups(), "zzz", None).scroll_after(false), Scroll::Top);
    }

    #[test]
    fn items_and_groups_from_labels() {
        let item: CommandItem = "Close Tab".into();
        assert_eq!(item, CommandItem::new("Close Tab"));
        let item = CommandItem::new("Split Right").detail("zones").shortcut("ctrl-shift-r");
        assert_eq!(item.detail.as_ref().map(|s| s.as_ref()), Some("zones"));
        assert_eq!(item.shortcut.as_ref().map(|s| s.as_ref()), Some("ctrl-shift-r"));
        assert!(!item.disabled);
        assert!(!item.checked);
        assert!(CommandItem::new("Consolas").checked(true).checked);
        let group = CommandGroup::new("Panes", [item.clone()]);
        assert_eq!(group.heading.as_ref().map(|s| s.as_ref()), Some("Panes"));
        assert_eq!(group.items, [item]);
        assert_eq!(CommandGroup::unnamed(["a"]).heading, None);
        // No separator unless asked for.
        assert!(!group.separator);
        assert!(CommandGroup::unnamed(["a"]).separator(true).separator);
    }
}
