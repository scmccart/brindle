//! Follows: https://ui.shadcn.com/docs/components/message-scroller
//!
//! `MessageScroller`: AI Elements' conversation, a scrolled list of
//! messages of different heights that sticks to its end.
//!
//! It is GPUI's `list` with `ListAlignment::Bottom`, so it starts at its
//! end and lays out only the items in view and the overdraw around them.
//! The owner keeps the items and tells the scroller what changed
//! ([`MessageScroller::splice`], as on a `ListState`); the scroller asks the
//! owner's `render_item` for an item by index when it needs one.
//!
//! While it is at its end ([`Follow::AtEnd`]) it stays there as items are
//! added or grow: the list keeps no scroll position then, and lays out
//! from the bottom. Once the user scrolls away ([`Follow::Away`]) the list
//! keeps its position, so the items in view stay where they are as items
//! are added below, and a scroll button (lucide `arrow-down`) shows; it
//! scrolls to the end and follows again. [`MessageScroller::scroll_page`]
//! is the owner's page keys' way in, [`MessageScroller::scroll_by`] a
//! drag's held past the view's edge, and [`MessageScroller::hold_follow`]
//! keeps the view in place while a drag is held, even at the end (OpenSpec
//! change `agents-chat-selection`). The button takes no focus: its
//! keyboard path is the owner's (a "scroll to bottom" action calling
//! [`MessageScroller::scroll_to_end`]).
//!
//! A top row (an agent zone's "Earlier messages") is an item of its own
//! before the owner's, shown while the owner says so
//! ([`MessageScroller::show_top_row`]) and rendered by the owner's
//! `render_top` ([`MessageScroller::with_top_row`]); the owner's indices
//! don't count it. GPUI's list draws its top padding above whichever item
//! is at its scroll position, not above its first item, so the row can't
//! be drawn there. Whether the row was in view in the last frame is
//! [`MessageScroller::top_row_in_view`], and a change of it calls the
//! owner's [`MessageScroller::on_top_row_view`] callback.
//!
//! Where the view is, as items change (OpenSpec change
//! `agents-zone-focus-and-scroll`, decision 2), in list indices (the top
//! row, while shown, is item 0):
//! 1. Following the end, the list keeps no position and lays out from the
//!    bottom: any splice or remeasure keeps the end in view.
//! 2. Away, a splice wholly before the item at the top moves its index by
//!    the change in count and keeps its offset.
//! 3. Away, a splice wholly after it leaves it.
//! 4. Away, a splice that replaces it keeps its index while that is among
//!    the new items, else takes the last new one, and keeps the offset, so
//!    an item growing at the top keeps its lines in view.
//! 5. Away, a splice that removes it puts the next item at the top, whole.
//! 6. An insert at the owner's start leaves whether the top row is in view
//!    to the next frame drawn. Away with the row the first item in view,
//!    the item that was first goes to the view's top (moving by at most the
//!    row's height), the row and the new items above it.
//! 7. An item at the top that shrank to its offset or less gives the top to
//!    the next item, once a frame has measured it.
//! 8. [`MessageScroller::remeasure_all`] measures every item again; away,
//!    the item at the top stays there at the same fraction of its height,
//!    once a frame has measured it.
//!
//! Rules 2 to 5 are [`top_after_splice`], 7 and 8 [`settle_anchor`] (a
//! settle that moves the view draws one more frame), 6 [`inserts_at_start`].

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, InteractiveElement, IntoElement, ListAlignment, ListOffset, ListState, ParentElement, Pixels,
    Render, SharedString, Styled, Window, canvas, div, list, px,
};

use crate::a11y::{Role, Semantic as _, Semantics};
use crate::components::Button;
use crate::components::scroll_bar::{ScrollBar, ScrollBarEvent, ScrollMetrics};
use crate::icon::Icon;
use crate::primitives::hit_targets::HitTargetExt;
use crate::style::{ButtonSize, ButtonVariant};

/// Whether a message scroller follows its end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Follow {
    /// At the end: it stays there as items are added or grow.
    #[default]
    AtEnd,
    /// Scrolled away: the items in view stay put, and the scroll button
    /// shows.
    Away,
}

impl Follow {
    /// After a scroll the list reports: at its end when the list let go of
    /// its scroll position, which a bottom-aligned list does exactly when
    /// it is scrolled to its end.
    pub fn after_scroll(is_scrolled: bool) -> Follow {
        if is_scrolled { Follow::Away } else { Follow::AtEnd }
    }

    /// After a frame: away from the end, but showing the last item's end
    /// (`last_bottom`, when the last item was drawn) at or above the view's
    /// bottom, it is at the end again (a page key brought it there).
    pub fn after_draw(self, last_bottom: Option<f32>, view_bottom: f32) -> Follow {
        match (self, last_bottom) {
            (Follow::Away, Some(bottom)) if bottom <= view_bottom + 0.5 => Follow::AtEnd,
            (Follow::Away, Some(_) | None) | (Follow::AtEnd, _) => self,
        }
    }
}

/// Which way a page key scrolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageDirection {
    Up,
    Down,
}

/// What a page key does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PageScroll {
    /// Scroll by this many pixels (up is negative), away from the end.
    By(f32),
    /// Scroll to the end, and follow it.
    ToEnd,
    /// Nothing to scroll that way.
    Nothing,
}

/// A page key's scroll: `page` pixels, or what is left that way. `above`
/// and `below` are how much of the items is hidden above and below the
/// view, `None` when that isn't known (an item there isn't in view, so it
/// is more than nothing). Down to within a page of the end goes to the end
/// and follows it.
pub fn page_scroll(dir: PageDirection, page: f32, above: Option<f32>, below: Option<f32>) -> PageScroll {
    match dir {
        PageDirection::Down => match below {
            Some(below) if below <= page => PageScroll::ToEnd,
            Some(_) | None => PageScroll::By(page),
        },
        PageDirection::Up => match above {
            Some(above) if above <= 0.5 => PageScroll::Nothing,
            Some(above) => PageScroll::By(-above.min(page)),
            None => PageScroll::By(-page),
        },
    }
}

/// The item at the view's top and how far into it the view starts, in
/// pixels (a list index and offset, as gpui's `ListOffset`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Top {
    pub item: usize,
    pub offset: f32,
}

impl Top {
    fn of(offset: ListOffset) -> Self {
        Self { item: offset.item_ix, offset: f32::from(offset.offset_in_item) }
    }

    fn list_offset(self) -> ListOffset {
        ListOffset { item_ix: self.item, offset_in_item: px(self.offset) }
    }
}

/// Where the view's top goes when the items in `old` (list indices) are
/// replaced by `count` items, while scrolled away (rules 2 to 5): a splice
/// wholly before the top item moves its index by the change in count and
/// keeps its offset, and one wholly after it leaves it; a splice that
/// replaces the top item keeps its index while that is among the new items,
/// else takes the last new item, and keeps the offset; one that removes it
/// puts the item after the removed run at the top.
pub fn top_after_splice(top: Top, old: Range<usize>, count: usize) -> Top {
    if old.end <= top.item {
        Top { item: top.item - old.len() + count, ..top }
    } else if old.start > top.item {
        top
    } else if count > 0 {
        Top { item: top.item.min(old.start + count - 1), ..top }
    } else {
        Top { item: old.start, offset: 0. }
    }
}

/// What the view's top waits on until a frame has measured its item
/// again: that the item didn't shrink under the offset (a splice that
/// replaced it, rule 7), or the offset at the same fraction of the item's
/// new height (every item measured again, rule 8).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    Offset { item: usize, offset: f32 },
    Fraction { item: usize, fraction: f32 },
}

impl Anchor {
    fn item(self) -> usize {
        match self {
            Anchor::Offset { item, .. } | Anchor::Fraction { item, .. } => item,
        }
    }

    fn with_item(self, item: usize) -> Self {
        match self {
            Anchor::Offset { offset, .. } => Anchor::Offset { item, offset },
            Anchor::Fraction { fraction, .. } => Anchor::Fraction { item, fraction },
        }
    }
}

/// The top once the anchor's item measures `height`: the item after it
/// when it shrank to its offset or less, the fraction's offset in it, or
/// nothing to change.
pub fn settle_anchor(anchor: Anchor, height: f32) -> Option<Top> {
    match anchor {
        Anchor::Offset { item, offset } => (height <= offset).then_some(Top { item: item + 1, offset: 0. }),
        Anchor::Fraction { item, fraction } => Some(Top { item, offset: fraction * height }),
    }
}

/// Whether a splice of the owner's items `old` by `count` inserts items at
/// the owner's start (rule 6): it starts at the first item and adds some.
pub fn inserts_at_start(old: &Range<usize>, count: usize) -> bool {
    old.start == 0 && count > old.len()
}

/// What revealing an item does ([`reveal_plan`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reveal {
    /// Drawn whole in view: nothing moves.
    InView,
    /// Put its top at the view's top: it is cut at the top, or taller than
    /// the view.
    ToTop,
    /// Scroll down this many pixels, so its end is at the view's bottom.
    By(f32),
    /// The last frame didn't draw it: the scroller finds it from the list.
    Undrawn,
}

/// How to reveal an item drawn at `drawn` (its top and bottom, `None` when
/// the last frame didn't draw it) in a view from `view.0` to `view.1`: the
/// least distance that shows it whole, or its top when it is taller than
/// the view.
pub fn reveal_plan(drawn: Option<(f32, f32)>, view: (f32, f32)) -> Reveal {
    let Some((top, bottom)) = drawn else { return Reveal::Undrawn };
    let (view_top, view_bottom) = view;
    if top >= view_top - 0.5 && bottom <= view_bottom + 0.5 {
        Reveal::InView
    } else if top < view_top || bottom - top > view_bottom - view_top {
        Reveal::ToTop
    } else {
        Reveal::By(bottom - view_bottom)
    }
}

/// How far up to scroll an item of height `item` drawn at the top of a
/// view of height `view` so its end is at the view's bottom, or `None`
/// when it fills the view (its top stays at the top).
pub fn end_at_bottom(item: f32, view: f32) -> Option<f32> {
    let room = view - item;
    (room > 0.).then_some(room)
}

type RenderItem = dyn FnMut(usize, &mut Window, &mut App) -> AnyElement;
type RenderTop = dyn FnMut(&mut Window, &mut App) -> AnyElement;
type TopRowView = dyn Fn(bool, &mut App);
type ItemsView = dyn Fn(Range<usize>, &mut App);
type ViewWidth = dyn Fn(Pixels, &mut App);

/// Where the last frame drew the view and the items in it.
#[derive(Default)]
struct Drawn {
    viewport: Option<Bounds<Pixels>>,
    /// The items drawn in view, by index, in the order drawn.
    items: Vec<(usize, Bounds<Pixels>)>,
}

/// The scrolled list. Create it with the item count and the owner's item
/// renderer, render it filling the room it is given, and tell it of
/// changes with [`splice`](Self::splice).
pub struct MessageScroller {
    state: ListState,
    follow: Follow,
    render_item: Rc<RefCell<Box<RenderItem>>>,
    drawn: Rc<RefCell<Drawn>>,
    /// The owner's top row, when it has one, and whether it is shown (the
    /// list's item 0).
    render_top: Option<Rc<RefCell<Box<RenderTop>>>>,
    top_shown: bool,
    /// Whether the top row was in view in the last frame.
    top_in_view: bool,
    on_top_row_view: Option<Rc<TopRowView>>,
    /// What the view's top waits on from the next frame (rules 7 and 8),
    /// while scrolled away.
    anchor: Option<Anchor>,
    /// The owner's items in view in the last frame, as last told.
    items_in_view: Option<Range<usize>>,
    on_items_view: Option<Rc<ItemsView>>,
    on_width: Option<Rc<ViewWidth>>,
    /// A revealed item below the view (list index), put at the view's top
    /// for the next frame to measure; while it waits the owner isn't told
    /// what is in view, since the view is still moving.
    revealing: Option<usize>,
    /// The owner's name for the scroll-to-end button, as a hit target.
    end_target: Option<SharedString>,
    /// What assistive technology calls the log ([`MessageScroller::set_name`]).
    name: Option<SharedString>,
    /// Held from following its end by its owner, during a drag
    /// ([`MessageScroller::hold_follow`]).
    held: bool,
    /// How many times it was scrolled ([`MessageScroller::scrolls`]).
    scrolls: u64,
}

/// The scroller's node: a log, named by its owner (`Conversation`), its
/// rows the owner's items with the owner's ids.
pub fn message_log_semantics(name: Option<&SharedString>) -> Semantics {
    Semantics::new(Role::Log).maybe_name(name.cloned())
}

/// How far beyond the view items are laid out ahead of a scroll.
const OVERDRAW: Pixels = px(512.);

impl MessageScroller {
    pub fn new(
        count: usize,
        render_item: impl FnMut(usize, &mut Window, &mut App) -> AnyElement + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let state = ListState::new(count, ListAlignment::Bottom, OVERDRAW);
        let scroller = cx.weak_entity();
        state.set_scroll_handler(move |event, _, cx| {
            let follow = Follow::after_scroll(event.is_scrolled);
            scroller
                .update(cx, |this, cx| {
                    this.scrolls += 1;
                    // Held, the view keeps its place even at the end.
                    let follow = if this.held { Follow::Away } else { follow };
                    if this.follow != follow {
                        this.follow = follow;
                        cx.notify();
                    }
                })
                .ok();
        });
        Self {
            state,
            follow: Follow::AtEnd,
            render_item: Rc::new(RefCell::new(Box::new(render_item))),
            drawn: Rc::default(),
            render_top: None,
            top_shown: false,
            top_in_view: false,
            on_top_row_view: None,
            anchor: None,
            items_in_view: None,
            on_items_view: None,
            on_width: None,
            revealing: None,
            end_target: None,
            name: None,
            held: false,
            scrolls: 0,
        }
    }

    /// What assistive technology calls the log.
    pub fn set_name(&mut self, name: impl Into<SharedString>) {
        self.name = Some(name.into());
    }

    /// Records the scroll-to-end button, while it shows, as a hit target
    /// under `name` (`primitives::hit_targets`, test instrumentation:
    /// nothing drawn changes). Without it, nothing is.
    pub fn set_end_hit_target(&mut self, name: impl Into<SharedString>) {
        self.end_target = Some(name.into());
    }

    /// Calls `on_view` with the owner's items in view (any part of them),
    /// after each frame that changed them.
    pub fn on_items_view(mut self, on_view: impl Fn(Range<usize>, &mut App) + 'static) -> Self {
        self.on_items_view = Some(Rc::new(on_view));
        self
    }

    /// Calls `on_width` with the view's width after each frame that laid it
    /// out at a new width (the first frame included).
    pub fn on_width(mut self, on_width: impl Fn(Pixels, &mut App) + 'static) -> Self {
        self.on_width = Some(Rc::new(on_width));
        self
    }

    /// The owner's top row, rendered by `render_top` while shown
    /// ([`show_top_row`](Self::show_top_row)).
    pub fn with_top_row(mut self, render_top: impl FnMut(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.render_top = Some(Rc::new(RefCell::new(Box::new(render_top))));
        self
    }

    /// Calls `on_view` with whether the top row is in view, after each
    /// frame that changed it.
    pub fn on_top_row_view(mut self, on_view: impl Fn(bool, &mut App) + 'static) -> Self {
        self.on_top_row_view = Some(Rc::new(on_view));
        self
    }

    /// The list's index of the owner's item `ix`.
    fn list_ix(&self, ix: usize) -> usize {
        ix + usize::from(self.top_shown)
    }

    /// Shows or hides the top row (a no-op without one). Shown, it comes
    /// in before the items, out of view unless the list shows its start;
    /// hidden while it was the first item in view, the view moves to the
    /// first item's top.
    pub fn show_top_row(&mut self, shown: bool, cx: &mut Context<Self>) {
        let shown = shown && self.render_top.is_some();
        if shown == self.top_shown {
            return;
        }
        if shown {
            self.splice_list(0..0, 1);
        } else {
            self.splice_list(0..1, 0);
            self.top_in_view = false;
        }
        self.top_shown = shown;
        cx.notify();
    }

    /// The top row changed (its height may have): it is measured again,
    /// the view kept where it was (rule 4).
    pub fn refresh_top_row(&mut self, cx: &mut Context<Self>) {
        if !self.top_shown {
            return;
        }
        self.splice_list(0..1, 1);
        cx.notify();
    }

    /// The list's items `old` replaced by `count`, the view's top kept by
    /// rules 2 to 5 while scrolled away (gpui's own rewrite of it, which
    /// puts a replaced top item's start at the top, is never relied on).
    /// A replaced top item waits on the next frame for rule 7; a pending
    /// anchor follows its item.
    fn splice_list(&mut self, old: Range<usize>, count: usize) {
        let was = Top::of(self.state.logical_scroll_top());
        self.state.splice(old.clone(), count);
        // A splice moves the indices under a pending reveal: it is dropped.
        self.revealing = None;
        if self.follow == Follow::AtEnd {
            self.anchor = None;
            return;
        }
        let top = top_after_splice(was, old.clone(), count);
        self.state.scroll_to(top.list_offset());
        let replaced = old.contains(&was.item);
        self.anchor = match (replaced, count > 0, self.anchor) {
            // Every item measured again, and this one replaced once more:
            // still the fraction of its height last drawn.
            (true, true, Some(anchor @ Anchor::Fraction { .. })) if anchor.item() == was.item => {
                Some(anchor.with_item(top.item))
            }
            (true, true, _) => Some(Anchor::Offset { item: top.item, offset: top.offset }),
            // The top item removed: the next is at the top, whole.
            (true, false, _) => None,
            (false, _, Some(anchor)) if anchor.item() == was.item => Some(anchor.with_item(top.item)),
            (false, _, Some(_) | None) => None,
        };
    }

    /// Whether the top row was in view in the last frame.
    pub fn top_row_in_view(&self) -> bool {
        self.top_in_view
    }

    /// The owner's items in `old` were replaced by `count` items (an item
    /// that changed is replaced by itself, so it is measured again), the
    /// view kept by the module's rules. Items inserted at the start while
    /// the top row is the first item in view put the item that was first at
    /// the view's top (it moves up by what showed of the row), so the
    /// inserted items and the row are above. Any insert at the start leaves
    /// whether the row is in view to the next frame (rule 6).
    pub fn splice(&mut self, old: Range<usize>, count: usize, cx: &mut Context<Self>) {
        let top = self.state.logical_scroll_top();
        let row_first = self.top_shown && self.follow == Follow::Away && top.item_ix == 0 && old == (0..0) && count > 0;
        if row_first {
            self.state.splice(self.list_ix(0)..self.list_ix(0), count);
            self.state.scroll_to(ListOffset { item_ix: self.list_ix(count), offset_in_item: px(0.) });
            self.anchor = None;
        } else {
            self.splice_list(self.list_ix(old.start)..self.list_ix(old.end), count);
        }
        if inserts_at_start(&old, count) {
            self.top_in_view = false;
        }
        cx.notify();
    }

    /// Every item, the top row included, measured again (rule 8): their
    /// heights changed with something only the owner knows (a text size, a
    /// font). Scrolled away, the item at the top stays there at the same
    /// fraction of its height once the next frame has measured it; at the
    /// end, the end stays in view.
    pub fn remeasure_all(&mut self, cx: &mut Context<Self>) {
        let count = self.state.item_count();
        let was = Top::of(self.state.logical_scroll_top());
        self.state.splice(0..count, count);
        if self.follow == Follow::Away {
            let drawn = self.drawn.borrow().items.iter().find(|(ix, _)| *ix == was.item).map(|(_, b)| f32::from(b.size.height));
            self.state.scroll_to(was.list_offset());
            self.anchor = Some(match drawn {
                Some(height) if height > 0. => Anchor::Fraction { item: was.item, fraction: was.offset / height },
                // Not drawn in the last frame: its offset, kept.
                Some(_) | None => Anchor::Offset { item: was.item, offset: was.offset },
            });
        } else {
            self.anchor = None;
        }
        cx.notify();
    }

    /// After a frame: the pending anchor, settled against the height its
    /// item was drawn at. A settle that moves the view draws again.
    fn settle(&mut self, cx: &mut Context<Self>) {
        let Some(anchor) = self.anchor.take() else { return };
        if self.follow == Follow::AtEnd {
            return;
        }
        let now = Top::of(self.state.logical_scroll_top());
        if now.item != anchor.item() {
            return;
        }
        let height = self.drawn.borrow().items.iter().find(|(ix, _)| *ix == now.item).map(|(_, b)| f32::from(b.size.height));
        let Some(height) = height else { return };
        // A replaced item is checked at the offset the view is at now.
        let anchor = match anchor {
            Anchor::Offset { item, .. } => Anchor::Offset { item, offset: now.offset },
            fraction @ Anchor::Fraction { .. } => fraction,
        };
        if let Some(top) = settle_anchor(anchor, height).filter(|top| *top != now) {
            self.state.scroll_to(top.list_offset());
            cx.notify();
        }
    }

    /// Every item replaced by `count` new ones, scrolled to the end.
    pub fn reset(&mut self, count: usize, cx: &mut Context<Self>) {
        self.state.reset(self.list_ix(count));
        self.follow = Follow::AtEnd;
        self.top_in_view = false;
        self.anchor = None;
        self.revealing = None;
        cx.notify();
    }

    /// As [`Self::reset`], but showing the list's start, away from its end
    /// (OpenSpec change `agents-tool-steps`, decision 8): a sheet opens at
    /// the top of what it shows, the scroll button taking it to the end.
    pub fn reset_at_start(&mut self, count: usize, cx: &mut Context<Self>) {
        self.state.reset(self.list_ix(count));
        self.state.scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.) });
        self.follow = Follow::Away;
        self.top_in_view = false;
        self.anchor = None;
        self.revealing = None;
        cx.notify();
    }

    /// The owner's items (the top row isn't one).
    pub fn item_count(&self) -> usize {
        self.state.item_count() - usize::from(self.top_shown)
    }

    pub fn follow(&self) -> Follow {
        self.follow
    }

    /// The list's scroll position (the end's while it follows).
    pub fn scroll_top(&self) -> ListOffset {
        self.state.logical_scroll_top()
    }

    /// Where the last frame drew the owner's item `ix` in view, if it did
    /// (window coordinates; the view itself is the `message-scroller`
    /// debug selector's bounds).
    pub fn item_bounds(&self, ix: usize) -> Option<Bounds<Pixels>> {
        let list_ix = self.list_ix(ix);
        self.drawn.borrow().items.iter().find(|(i, _)| *i == list_ix).map(|(_, b)| *b)
    }

    /// Where the last frame drew the view (window coordinates), if it drew
    /// one: an owner's drag held past its edge scrolls from it.
    pub fn viewport(&self) -> Option<Bounds<Pixels>> {
        self.drawn.borrow().viewport
    }

    /// Scrolls to the end and follows it.
    pub fn scroll_to_end(&mut self, cx: &mut Context<Self>) {
        self.scrolls += 1;
        self.follow_end(cx);
    }

    /// Follows the end, as [`Self::scroll_to_end`] and a frame that shows
    /// the end again do.
    fn follow_end(&mut self, cx: &mut Context<Self>) {
        self.state.scroll_to(ListOffset { item_ix: self.state.item_count(), offset_in_item: px(0.) });
        self.follow = Follow::AtEnd;
        self.anchor = None;
        self.revealing = None;
        cx.notify();
    }

    /// A page up or down, from what the last frame showed: a view's height
    /// less a line's worth, so a line stays in view across the page.
    pub fn scroll_page(&mut self, dir: PageDirection, cx: &mut Context<Self>) {
        let (top, above, below, page) = {
            let drawn = self.drawn.borrow();
            let Some(viewport) = drawn.viewport else { return };
            let count = self.state.item_count();
            let top = drawn.items.iter().find(|(_, b)| b.bottom() > viewport.top()).copied();
            let above = drawn
                .items
                .iter()
                .find(|(ix, _)| *ix == 0)
                .map(|(_, b)| f32::from(viewport.top() - b.top()).max(0.));
            let below = drawn
                .items
                .iter()
                .find(|(ix, _)| *ix + 1 == count)
                .map(|(_, b)| f32::from(b.bottom() - viewport.bottom()).max(0.));
            let page = (f32::from(viewport.size.height) - 24.).max(24.);
            (top, above, below, page)
        };
        match page_scroll(dir, page, above, below) {
            PageScroll::Nothing => {}
            PageScroll::ToEnd => self.scroll_to_end(cx),
            PageScroll::By(distance) => {
                // From where the view shows now: a list at its end keeps no
                // position of its own to scroll from.
                if let (Some((ix, bounds)), Some(viewport)) = (top, self.drawn.borrow().viewport) {
                    self.state.scroll_to(ListOffset { item_ix: ix, offset_in_item: viewport.top() - bounds.top() });
                }
                self.state.scroll_by(px(distance));
                self.scrolls += 1;
                self.follow = Follow::Away;
                cx.notify();
            }
        }
    }

    /// The view's top as a position, from what the last frame showed: a
    /// list at its end keeps none of its own to scroll from.
    fn pin_top(&mut self) -> bool {
        let top = {
            let drawn = self.drawn.borrow();
            let Some(viewport) = drawn.viewport else { return false };
            drawn
                .items
                .iter()
                .find(|(_, b)| b.bottom() > viewport.top())
                .map(|(ix, b)| ListOffset { item_ix: *ix, offset_in_item: viewport.top() - b.top() })
        };
        if let Some(top) = top {
            self.state.scroll_to(top);
        }
        true
    }

    /// Scrolls by `delta` (down is positive) from what the last frame
    /// showed, by the owner (a drag held past the view's edge, OpenSpec
    /// change `agents-chat-selection`): away from the end, the scroll button
    /// showing, until a frame shows the end again (`Follow::after_draw`),
    /// unless the owner holds the follow.
    pub fn scroll_by(&mut self, delta: Pixels, cx: &mut Context<Self>) {
        if !self.pin_top() {
            return;
        }
        self.state.scroll_by(delta);
        self.scrolls += 1;
        self.follow = Follow::Away;
        self.anchor = None;
        self.revealing = None;
        cx.notify();
    }

    /// Holds the scroller from following its end while `hold` (a drag in
    /// progress): the view keeps its place as items are added or grow at
    /// the end, kept by the module's rules as when scrolled away, and the
    /// scroll button doesn't show for it. Let go, it follows its end again
    /// once a frame shows the end.
    pub fn hold_follow(&mut self, hold: bool, cx: &mut Context<Self>) {
        if self.held == hold {
            return;
        }
        self.held = hold;
        if hold && self.follow == Follow::AtEnd && self.pin_top() {
            self.follow = Follow::Away;
            self.anchor = None;
        }
        cx.notify();
    }

    /// Whether the owner holds the scroller from following its end.
    pub fn follow_held(&self) -> bool {
        self.held
    }

    /// How many times the wheel, the bar, the scroll button or the owner
    /// scrolled the view. Items that change under it, or an end it follows,
    /// count nothing, so an owner can tell the two kinds of move apart.
    pub fn scrolls(&self) -> u64 {
        self.scrolls
    }

    /// Scrolls the least distance that shows the owner's item `ix` whole,
    /// or its top when it is taller than the view, from what the last frame
    /// showed ([`reveal_plan`]); an item drawn whole in view stays put.
    /// Revealing the end follows it again (`Follow::after_draw`).
    pub fn reveal(&mut self, ix: usize, cx: &mut Context<Self>) {
        let list_ix = self.list_ix(ix);
        let (plan, top, first) = {
            let drawn = self.drawn.borrow();
            let Some(viewport) = drawn.viewport else { return };
            let bounds = drawn.items.iter().find(|(i, _)| *i == list_ix).map(|(_, b)| *b);
            let plan = reveal_plan(
                bounds.map(|b| (f32::from(b.top()), f32::from(b.bottom()))),
                (f32::from(viewport.top()), f32::from(viewport.bottom())),
            );
            // What the view shows now, as a position: a list at its end
            // keeps none, and gpui's own reveal would read the end as the
            // top.
            let top = drawn
                .items
                .iter()
                .find(|(_, b)| b.bottom() > viewport.top())
                .map(|(i, b)| ListOffset { item_ix: *i, offset_in_item: viewport.top() - b.top() });
            (plan, top, drawn.items.iter().map(|(i, _)| *i).min())
        };
        self.revealing = None;
        match plan {
            Reveal::InView => return,
            Reveal::ToTop => self.state.scroll_to(ListOffset { item_ix: list_ix, offset_in_item: px(0.) }),
            Reveal::By(distance) => {
                if let Some(top) = top {
                    self.state.scroll_to(top);
                }
                self.state.scroll_by(px(distance));
            }
            Reveal::Undrawn => {
                // Its top at the view's top, where it is sure to be drawn
                // and measured; below the view, the next frame then moves
                // its end to the view's bottom (`finish_reveal`), the least
                // distance. gpui's `scroll_to_reveal_item` counts an
                // unmeasured item as no height, leaving it under the view.
                self.state.scroll_to(ListOffset { item_ix: list_ix, offset_in_item: px(0.) });
                let below = first.is_none_or(|first| list_ix > first);
                self.revealing = below.then_some(list_ix);
            }
        }
        self.scrolls += 1;
        self.follow = Follow::Away;
        self.anchor = None;
        cx.notify();
    }

    /// After the frame that drew a revealed item below the view at the
    /// view's top: its end goes to the view's bottom when it fits.
    fn finish_reveal(&mut self, list_ix: usize, cx: &mut Context<Self>) {
        if self.revealing != Some(list_ix) {
            return;
        }
        self.revealing = None;
        let (bounds, viewport) = {
            let drawn = self.drawn.borrow();
            (drawn.items.iter().find(|(i, _)| *i == list_ix).map(|(_, b)| *b), drawn.viewport)
        };
        if let (Some(bounds), Some(viewport)) = (bounds, viewport)
            && let Some(up) = end_at_bottom(f32::from(bounds.size.height), f32::from(viewport.size.height))
        {
            self.state.scroll_to(ListOffset { item_ix: list_ix, offset_in_item: viewport.top() - bounds.top() });
            self.state.scroll_by(px(-up));
        }
        // The rest of the same reveal.
        self.scrolls += 1;
        // A frame tells the owner what is in view now.
        cx.notify();
    }
}

impl Render for MessageScroller {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.drawn.borrow_mut().items.clear();
        let render_item = self.render_item.clone();
        let render_top = self.render_top.clone().filter(|_| self.top_shown);
        let drawn = self.drawn.clone();
        let items = list(self.state.clone(), move |ix, window, cx| {
            let item = match (&render_top, ix) {
                (Some(top), 0) => (top.borrow_mut())(window, cx),
                (Some(_), ix) => (render_item.borrow_mut())(ix - 1, window, cx),
                (None, ix) => (render_item.borrow_mut())(ix, window, cx),
            };
            let drawn = drawn.clone();
            // Each item drawn in view records where, for the page keys.
            div()
                .relative()
                .child(item)
                .child(
                    canvas(move |bounds, _, _| drawn.borrow_mut().items.push((ix, bounds)), |_, _, _, _| {})
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                )
                .into_any_element()
        })
        .size_full();
        let drawn = self.drawn.clone();
        let scroller = cx.weak_entity();
        let follow = self.follow;
        let count = self.state.item_count();
        let after_draw = scroller.clone();
        let top_shown = self.top_shown;
        let top_was_in_view = self.top_in_view;
        let on_top_row_view = self.on_top_row_view.clone();
        let settling = self.anchor.is_some();
        let told = self.items_in_view.clone();
        let on_items_view = self.on_items_view.clone();
        let on_width = self.on_width.clone();
        let revealing = self.revealing;
        let held = self.held;
        // The bar from the last layout's offsets (OpenSpec change
        // `agents-ui-reference-gaps`, decision 9), in a gutter kept always.
        // A list at its end (bottom-aligned, no scroll top of its own) gives
        // the whole content's height as its offset: the most is the end.
        let view = f32::from(self.state.viewport_bounds().size.height);
        let most = f32::from(self.state.max_offset_for_scrollbar().y);
        let offset = -f32::from(self.state.scroll_px_offset_for_scrollbar().y);
        let metrics = ScrollMetrics { view, content: view + most, offset: offset.clamp(0., most) };
        let dragged = scroller.clone();
        let bar = ScrollBar::new("message-scroller-bar", metrics).on_scroll(move |event, _, cx| {
            dragged.update(cx, |this, cx| this.scroll_bar_event(event, cx)).ok();
        });
        let column = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(items)
            // After the items (drawn first), the view: where it is, and
            // whether a page key brought the list back to its end.
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let (last_bottom, top_in_view, in_view) = {
                            let mut drawn = drawn.borrow_mut();
                            let width_was = drawn.viewport.map(|viewport| viewport.size.width);
                            if width_was != Some(bounds.size.width)
                                && let Some(on_width) = on_width.clone()
                            {
                                let width = bounds.size.width;
                                cx.defer(move |cx| on_width(width, cx));
                            }
                            drawn.viewport = Some(bounds);
                            let last_bottom = drawn
                                .items
                                .iter()
                                .find(|(ix, _)| *ix + 1 == count)
                                .map(|(_, b)| f32::from(b.bottom()));
                            let top_in_view = top_shown
                                && drawn.items.iter().any(|(ix, b)| *ix == 0 && b.bottom() > bounds.top());
                            // The owner's items with any part in view.
                            let owners = drawn
                                .items
                                .iter()
                                .filter(|(ix, b)| {
                                    !(top_shown && *ix == 0) && b.bottom() > bounds.top() && b.top() < bounds.bottom()
                                })
                                .map(|(ix, _)| ix - usize::from(top_shown));
                            let in_view = owners.clone().min().zip(owners.max()).map_or(0..0, |(lo, hi)| lo..hi + 1);
                            (last_bottom, top_in_view, in_view)
                        };
                        if revealing.is_none() && told.as_ref() != Some(&in_view) {
                            after_draw.update(cx, |this, _| this.items_in_view = Some(in_view.clone())).ok();
                            if let Some(on_view) = on_items_view.clone() {
                                cx.defer(move |cx| on_view(in_view, cx));
                            }
                        }
                        if top_in_view != top_was_in_view {
                            after_draw
                                .update(cx, |this, _| this.top_in_view = top_in_view)
                                .ok();
                            if let Some(on_view) = on_top_row_view.clone() {
                                cx.defer(move |cx| on_view(top_in_view, cx));
                            }
                        }
                        if !held && follow.after_draw(last_bottom, f32::from(bounds.bottom())) != follow {
                            after_draw.update(cx, |this, cx| this.follow_end(cx)).ok();
                        } else if let Some(ix) = revealing {
                            let finish = after_draw.clone();
                            cx.defer(move |cx| {
                                finish.update(cx, |this, cx| this.finish_reveal(ix, cx)).ok();
                            });
                        } else if settling {
                            // After the frame, so its notify draws another.
                            let settle = after_draw.clone();
                            cx.defer(move |cx| {
                                settle.update(cx, |this, cx| this.settle(cx)).ok();
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .children((self.follow == Follow::Away && !self.held).then(|| {
                // The button occludes what it is drawn over, so a press on it
                // isn't also a press on the item under it (a selectable
                // text's, `agents-chat-selection`).
                div().absolute().bottom_4().left_0().right_0().flex().justify_center().child(
                    div().occlude().child(
                        Button::icon_only("message-scroller-end", Icon::ArrowDown, "Scroll to bottom")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::IconSm)
                            .rounded_full()
                            .on_click(move |_, _, cx| {
                                scroller.update(cx, |this, cx| this.scroll_to_end(cx)).ok();
                            })
                            .maybe_hit_target(self.end_target.clone()),
                    ),
                )
            }));
        div()
            .id("ui-message-scroller")
            .semantics(&message_log_semantics(self.name.as_ref()))
            .debug_selector(|| "message-scroller".into())
            .relative()
            .size_full()
            .min_h_0()
            .flex()
            .flex_row()
            .child(column)
            .child(bar)
    }
}

impl MessageScroller {
    /// The scroll bar's drag and track presses: a drag sets the list's
    /// offset, away from the end unless it reached it, and a track press
    /// pages as the page keys do.
    fn scroll_bar_event(&mut self, event: ScrollBarEvent, cx: &mut Context<Self>) {
        match event {
            ScrollBarEvent::DragStarted => self.state.scrollbar_drag_started(),
            ScrollBarEvent::DragEnded => self.state.scrollbar_drag_ended(),
            ScrollBarEvent::DraggedTo { offset } => {
                self.state.set_offset_from_scrollbar(gpui::point(px(0.), px(-offset)));
                self.scrolls += 1;
                let most = f32::from(self.state.max_offset_for_scrollbar().y);
                self.follow = if offset >= most - 0.5 { Follow::AtEnd } else { Follow::Away };
                self.anchor = None;
                self.revealing = None;
                cx.notify();
            }
            ScrollBarEvent::Page { toward_end } => {
                self.scroll_page(if toward_end { PageDirection::Down } else { PageDirection::Up }, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext, Entity, Modifiers, MouseButton, ScrollDelta, ScrollEvent, ScrollSource, TouchPhase, VisualTestContext, point};

    use super::*;
    use crate::test_support;

    #[test]
    fn follow_comes_from_the_lists_scroll_position() {
        assert_eq!(Follow::after_scroll(false), Follow::AtEnd);
        assert_eq!(Follow::after_scroll(true), Follow::Away);
        assert_eq!(Follow::default(), Follow::AtEnd);
    }

    #[test]
    fn page_keys_scroll_a_page_or_to_the_end() {
        use PageDirection::{Down, Up};
        // Down within a page of the end goes there and follows it.
        assert_eq!(page_scroll(Down, 300., None, Some(120.)), PageScroll::ToEnd);
        assert_eq!(page_scroll(Down, 300., None, Some(0.)), PageScroll::ToEnd);
        assert_eq!(page_scroll(Down, 300., None, Some(900.)), PageScroll::By(300.));
        assert_eq!(page_scroll(Down, 300., Some(0.), None), PageScroll::By(300.));
        // Up a page, what is left, or nothing at the top.
        assert_eq!(page_scroll(Up, 300., None, None), PageScroll::By(-300.));
        assert_eq!(page_scroll(Up, 300., Some(120.), None), PageScroll::By(-120.));
        assert_eq!(page_scroll(Up, 300., Some(0.), Some(50.)), PageScroll::Nothing);
    }

    /// Twenty items 50px tall in a 300px view, each growable.
    struct Host {
        scroller: Entity<MessageScroller>,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(400.)).h(px(300.)).flex().flex_col().child(self.scroller.clone())
        }
    }

    fn host(heights: Rc<RefCell<Vec<f32>>>) -> (Entity<MessageScroller>, &'static mut VisualTestContext) {
        let mut app = test_support::app();
        let (host, cx) = app.add_window_view(move |_, cx| {
            let count = heights.borrow().len();
            let heights = heights.clone();
            let scroller = cx.new(|cx| {
                MessageScroller::new(
                    count,
                    move |ix, _, _| div().h(px(heights.borrow()[ix])).w_full().into_any_element(),
                    cx,
                )
            });
            Host { scroller }
        });
        let scroller = host.read_with(cx, |host, _| host.scroller.clone());
        let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
        cx.run_until_parked();
        (scroller, cx)
    }

    /// A scroller as wide as its host's `width`, telling its widths.
    struct WidthHost {
        scroller: Entity<MessageScroller>,
        width: f32,
    }

    impl Render for WidthHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(self.width)).h(px(300.)).flex().flex_col().child(self.scroller.clone())
        }
    }

    /// The owner is told the view's width after the first frame and after
    /// each frame that changed it, not after one that kept it.
    #[test]
    fn the_owner_is_told_each_new_width() {
        let mut app = test_support::app();
        let seen: Rc<RefCell<Vec<f32>>> = Rc::default();
        let widths = seen.clone();
        let (host, cx) = app.add_window_view(move |_, cx| {
            let widths = widths.clone();
            let scroller = cx.new(|cx| {
                MessageScroller::new(1, |_, _, _| div().h(px(20.)).w_full().into_any_element(), cx)
                    .on_width(move |width, _| widths.borrow_mut().push(f32::from(width)))
            });
            WidthHost { scroller, width: 400. }
        });
        cx.run_until_parked();
        let first = seen.borrow().clone();
        assert_eq!(first.len(), 1, "the first frame: {first:?}");
        let scroller = host.read_with(cx, |host, _| host.scroller.clone());
        cx.update(|_, cx| scroller.update(cx, |_, cx| cx.notify()));
        cx.run_until_parked();
        assert_eq!(seen.borrow().len(), 1, "the same width");
        cx.update(|_, cx| {
            host.update(cx, |host, cx| {
                host.width = 300.;
                cx.notify();
            })
        });
        cx.run_until_parked();
        let widths = seen.borrow().clone();
        assert_eq!(widths.len(), 2, "{widths:?}");
        assert!(widths[1] < widths[0], "narrower: {widths:?}");
    }

    fn item_bounds(scroller: &Entity<MessageScroller>, ix: usize, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        scroller.read_with(cx, |s, _| s.drawn.borrow().items.iter().find(|(i, _)| *i == ix).map(|(_, b)| *b))
    }

    fn redraw(scroller: &Entity<MessageScroller>, cx: &mut VisualTestContext) {
        cx.update(|_, cx| scroller.update(cx, |_, cx| cx.notify()));
        cx.run_until_parked();
    }

    /// The spec's "Growing last item": at the end, the last item grows by
    /// ten lines and its end stays in view.
    #[test]
    fn a_growing_last_item_stays_in_view() {
        let heights = Rc::new(RefCell::new(vec![50.; 20]));
        let (scroller, cx) = host(heights.clone());
        let last = item_bounds(&scroller, 19, cx).expect("the end shows first");
        assert_eq!(f32::from(last.bottom()), 300.);
        heights.borrow_mut()[19] = 50. + 10. * 20.;
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.splice(19..20, 1, cx)));
        cx.run_until_parked();
        let last = item_bounds(&scroller, 19, cx).expect("the last item in view");
        assert_eq!((f32::from(last.bottom()), f32::from(last.size.height)), (300., 250.));
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::AtEnd);
    }

    /// The spec's "Told apart from items changing": the wheel, a page key,
    /// the owner's scroll and the way back to the end each count; an item
    /// that grows, comes, or goes, at the end or away from it, doesn't.
    #[test]
    fn only_a_scroll_counts_as_one() {
        let heights = Rc::new(RefCell::new(vec![50.; 20]));
        let (scroller, cx) = host(heights.clone());
        let scrolls = |cx: &mut VisualTestContext| scroller.read_with(cx, |s, _| s.scrolls());
        let change = |cx: &mut VisualTestContext| {
            heights.borrow_mut()[19] += 20.;
            heights.borrow_mut().push(50.);
            let count = heights.borrow().len();
            cx.update(|_, cx| scroller.update(cx, |s, cx| s.splice(19..count - 1, count - 19, cx)));
            cx.run_until_parked();
            heights.borrow_mut().pop();
            cx.update(|_, cx| scroller.update(cx, |s, cx| s.splice(count - 1..count, 0, cx)));
            cx.run_until_parked();
        };
        change(cx);
        assert_eq!(scrolls(cx), 0, "at the end");
        cx.simulate_event(ScrollEvent {
            position: point(px(100.), px(100.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(120.))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
            source: ScrollSource::Pointer,
        });
        cx.run_until_parked();
        let mut last = scrolls(cx);
        assert!(last > 0, "the wheel");
        change(cx);
        assert_eq!(scrolls(cx), last, "away from it");
        let owner: [fn(&mut MessageScroller, &mut Context<MessageScroller>); 4] = [
            |s, cx| s.scroll_page(PageDirection::Up, cx),
            |s, cx| s.scroll_by(px(-20.), cx),
            |s, cx| s.reveal(0, cx),
            |s, cx| s.scroll_to_end(cx),
        ];
        for scroll in owner {
            cx.update(|_, cx| scroller.update(cx, scroll));
            cx.run_until_parked();
            assert!(scrolls(cx) > last);
            last = scrolls(cx);
        }
    }

    /// The spec's "Dragged away from the end" (OpenSpec change
    /// `agents-ui-reference-gaps`): at the end, a drag of the bar's thumb up
    /// scrolls away, so the scroll button shows and an item added at the
    /// end moves nothing in view; dragging back to the bottom follows again.
    #[test]
    fn a_thumb_dragged_up_scrolls_away() {
        let heights = Rc::new(RefCell::new(vec![50.; 20]));
        let (scroller, cx) = host(heights.clone());
        redraw(&scroller, cx);
        let thumb = cx.debug_bounds("scroll-bar-thumb").expect("a thumb: 1000px in a 300px view");
        let grab = thumb.center();
        cx.simulate_mouse_down(grab, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        let up = point(grab.x, grab.y - px(60.));
        cx.simulate_mouse_move(up, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(up, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::Away);
        let before: Vec<_> = scroller.read_with(cx, |s, _| s.drawn.borrow().items.clone());
        heights.borrow_mut().push(50.);
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.splice(20..20, 1, cx)));
        cx.run_until_parked();
        let after: Vec<_> = scroller.read_with(cx, |s, _| s.drawn.borrow().items.clone());
        assert_eq!(before.iter().filter(|(ix, _)| *ix < 20).collect::<Vec<_>>(), after.iter().filter(|(ix, _)| *ix < 20).collect::<Vec<_>>());
        // Back down past the bottom: at the end, following.
        let thumb = cx.debug_bounds("scroll-bar-thumb").expect("a thumb");
        cx.simulate_mouse_down(thumb.center(), MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        let down = point(thumb.center().x, thumb.center().y + px(400.));
        cx.simulate_mouse_move(down, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(down, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::AtEnd);
    }

    /// The spec's "Scrolled by the owner" (OpenSpec change
    /// `agents-chat-selection`): at its top, a scroll by 40 pixels moves
    /// the items 40 pixels up and shows the scroll button.
    #[test]
    fn a_scroll_by_the_owner_moves_the_items_and_shows_the_button() {
        let heights = Rc::new(RefCell::new(vec![50.; 20]));
        let (scroller, cx) = host(heights);
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.reset_at_start(20, cx)));
        redraw(&scroller, cx);
        let before = item_bounds(&scroller, 2, cx).expect("item 2 at the top");
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.scroll_by(px(40.), cx)));
        redraw(&scroller, cx);
        let after = item_bounds(&scroller, 2, cx).expect("still in view");
        assert_eq!(after.top(), before.top() - px(40.));
        // Away and not held: the scroll button shows.
        assert_eq!(scroller.read_with(cx, |s, _| (s.follow(), s.follow_held())), (Follow::Away, false));
        let button = point(px(200.), px(300. - 16. - 14.));
        cx.simulate_click(button, Modifiers::none());
        redraw(&scroller, cx);
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::AtEnd, "the button took it to the end");
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.reset_at_start(20, cx)));
        redraw(&scroller, cx);
        // Scrolled down past its end, it follows again.
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.scroll_by(px(5000.), cx)));
        redraw(&scroller, cx);
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::AtEnd);
    }

    /// The spec's "Held from following": at its end and held, an item added
    /// at the end moves nothing in view, and no scroll button shows; let
    /// go at its end, it follows its end again.
    #[test]
    fn a_held_scroller_keeps_its_items_in_view_until_let_go() {
        let heights = Rc::new(RefCell::new(vec![50.; 20]));
        let (scroller, cx) = host(heights.clone());
        redraw(&scroller, cx);
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.hold_follow(true, cx)));
        redraw(&scroller, cx);
        let before = item_bounds(&scroller, 19, cx).expect("the end in view");
        assert_eq!(f32::from(before.bottom()), 300.);
        heights.borrow_mut().push(80.);
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.splice(20..20, 1, cx)));
        redraw(&scroller, cx);
        assert_eq!(item_bounds(&scroller, 19, cx), Some(before), "held: the items in view stay");
        assert!(scroller.read_with(cx, |s, _| s.follow_held()));
        // Scrolled to the end while held: still held, no follow.
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.scroll_by(px(80.), cx)));
        redraw(&scroller, cx);
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::Away);
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.hold_follow(false, cx)));
        redraw(&scroller, cx);
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::AtEnd, "let go at its end: following");
        heights.borrow_mut().push(50.);
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.splice(21..21, 1, cx)));
        redraw(&scroller, cx);
        assert_eq!(item_bounds(&scroller, 21, cx).map(|b| f32::from(b.bottom())), Some(300.));
    }

    /// The spec's "Scrolled away": scrolled up, an item added at the end
    /// moves nothing in view, and the scroll button shows; it goes back to
    /// the end.
    #[test]
    fn an_item_added_while_away_leaves_the_view_alone() {
        let heights = Rc::new(RefCell::new(vec![50.; 20]));
        let (scroller, cx) = host(heights.clone());
        cx.simulate_event(ScrollEvent {
            position: point(px(200.), px(150.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(120.))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
            source: ScrollSource::Pointer,
        });
        redraw(&scroller, cx);
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::Away);
        let offset = |s: &MessageScroller| {
            let top = s.scroll_top();
            (top.item_ix, top.offset_in_item)
        };
        let top = scroller.read_with(cx, |s, _| offset(s));
        let shown = item_bounds(&scroller, 15, cx);
        heights.borrow_mut().push(80.);
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.splice(20..20, 1, cx)));
        cx.run_until_parked();
        assert_eq!(scroller.read_with(cx, |s, _| offset(s)), top);
        assert_eq!(item_bounds(&scroller, 15, cx), shown);
        assert!(shown.is_some());
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::Away);
        // The button: a press scrolls to the end, which follows again.
        let button = point(px(200.), px(300. - 16. - 14.));
        cx.simulate_click(button, Modifiers::none());
        redraw(&scroller, cx);
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::AtEnd);
        assert_eq!(item_bounds(&scroller, 20, cx).map(|b| f32::from(b.bottom())), Some(300.));
    }

    /// OpenSpec change `agents-tool-steps` 2.3: reset at its start, the
    /// first item is at the top, the scroll button shows, and the last item
    /// growing moves nothing in view; scrolled to the end, it follows.
    #[test]
    fn a_reset_at_the_start_shows_the_first_item() {
        let heights = Rc::new(RefCell::new(vec![50.; 20]));
        let (scroller, cx) = host(heights.clone());
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.reset_at_start(20, cx)));
        redraw(&scroller, cx);
        assert_eq!(item_bounds(&scroller, 0, cx).map(|b| f32::from(b.top())), Some(0.));
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::Away, "the scroll button shows");
        heights.borrow_mut()[19] = 400.;
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.splice(19..20, 1, cx)));
        redraw(&scroller, cx);
        assert_eq!(item_bounds(&scroller, 0, cx).map(|b| f32::from(b.top())), Some(0.), "unmoved");
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.scroll_to_end(cx)));
        redraw(&scroller, cx);
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::AtEnd);
        heights.borrow_mut()[19] = 500.;
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.splice(19..20, 1, cx)));
        redraw(&scroller, cx);
        assert_eq!(item_bounds(&scroller, 19, cx).map(|b| f32::from(b.bottom())), Some(300.), "it follows");
    }

    /// Page up leaves the end and page down comes back to it.
    #[test]
    fn page_keys_leave_and_reach_the_end() {
        let heights = Rc::new(RefCell::new(vec![50.; 20]));
        let (scroller, cx) = host(heights);
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.scroll_page(PageDirection::Up, cx)));
        redraw(&scroller, cx);
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::Away);
        // 276px up from the end: the last item is out of view, and the
        // one that was at the top is at the bottom.
        assert_eq!(item_bounds(&scroller, 19, cx), None);
        let fifteenth = item_bounds(&scroller, 14, cx).map(|b| f32::from(b.top()));
        assert_eq!(fifteenth, Some(276.));
        // Down a page shows the end again, and follows it.
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.scroll_page(PageDirection::Down, cx)));
        cx.run_until_parked();
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::AtEnd);
        assert_eq!(item_bounds(&scroller, 19, cx).map(|b| f32::from(b.bottom())), Some(300.));
    }

    #[test]
    fn a_page_key_that_reaches_the_end_follows_it() {
        assert_eq!(Follow::Away.after_draw(Some(300.), 300.), Follow::AtEnd);
        assert_eq!(Follow::Away.after_draw(Some(299.), 300.), Follow::AtEnd);
        assert_eq!(Follow::Away.after_draw(Some(420.), 300.), Follow::Away);
        assert_eq!(Follow::Away.after_draw(None, 300.), Follow::Away);
        assert_eq!(Follow::AtEnd.after_draw(Some(420.), 300.), Follow::AtEnd);
    }

    /// A 40px top row over [`host`]'s items, shown; gives the scroller and
    /// the top row's view changes as the callback saw them.
    fn host_with_top(
        heights: Rc<RefCell<Vec<f32>>>,
    ) -> (Entity<MessageScroller>, Rc<RefCell<Vec<bool>>>, &'static mut VisualTestContext) {
        let mut app = test_support::app();
        let seen: Rc<RefCell<Vec<bool>>> = Rc::default();
        let views = seen.clone();
        let (host, cx) = app.add_window_view(move |_, cx| {
            let count = heights.borrow().len();
            let heights = heights.clone();
            let views = views.clone();
            let scroller = cx.new(|cx| {
                let mut scroller = MessageScroller::new(
                    count,
                    move |ix, _, _| div().h(px(heights.borrow()[ix])).w_full().into_any_element(),
                    cx,
                )
                .with_top_row(|_, _| div().h(px(40.)).w_full().into_any_element())
                .on_top_row_view(move |in_view, _| views.borrow_mut().push(in_view));
                scroller.show_top_row(true, cx);
                scroller
            });
            Host { scroller }
        });
        let scroller = host.read_with(cx, |host, _| host.scroller.clone());
        let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
        cx.run_until_parked();
        (scroller, seen, cx)
    }

    /// Items spliced in at the owner's start, with heights of 50px.
    fn prepend(scroller: &Entity<MessageScroller>, heights: &Rc<RefCell<Vec<f32>>>, count: usize, cx: &mut VisualTestContext) {
        heights.borrow_mut().splice(0..0, std::iter::repeat_n(50., count));
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.splice(0..0, count, cx)));
        cx.run_until_parked();
    }

    fn scroll_to(scroller: &Entity<MessageScroller>, top: ListOffset, cx: &mut VisualTestContext) {
        cx.update(|_, cx| {
            scroller.update(cx, |s, cx| {
                s.state.scroll_to(top);
                s.follow = Follow::Away;
                cx.notify();
            })
        });
        cx.run_until_parked();
    }

    /// Task 5.1's spike, with its outcome: GPUI's list draws its top padding
    /// above whichever item is at its scroll position, so the top row is the
    /// list's item 0. Items spliced in at the owner's start keep every item
    /// in view where it was, following the end or away from it, with or
    /// without a last item standing for the working row; with the row
    /// itself in view, the item that was first goes to the view's top,
    /// moving by at most the row's height.
    #[test]
    fn items_spliced_in_at_the_start_keep_the_view() {
        for working in [false, true] {
            let mut items = vec![50.; 20];
            if working {
                items.push(30.);
            }
            let last = items.len();
            let heights = Rc::new(RefCell::new(items));
            let (scroller, _, cx) = host_with_top(heights.clone());
            assert_eq!(scroller.read_with(cx, |s, _| s.item_count()), last);

            // Following the end: the last item stays at the bottom.
            let end = item_bounds(&scroller, last, cx).expect("the end shows first");
            prepend(&scroller, &heights, 3, cx);
            assert_eq!(item_bounds(&scroller, last + 3, cx), Some(end), "working: {working}");
            assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::AtEnd);

            // Away, the row out of view: nothing in view moves.
            scroll_to(&scroller, ListOffset { item_ix: 8, offset_in_item: px(20.) }, cx);
            let shown = item_bounds(&scroller, 10, cx).expect("item 10 in view");
            assert!(!scroller.read_with(cx, |s, _| s.top_row_in_view()));
            prepend(&scroller, &heights, 3, cx);
            assert_eq!(item_bounds(&scroller, 13, cx), Some(shown), "working: {working}");
            assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::Away);

            // Away, the row in view (scrolled 10px into it): the first item
            // goes to the top, 30px up, and the row and the new items are
            // above the view.
            scroll_to(&scroller, ListOffset { item_ix: 0, offset_in_item: px(10.) }, cx);
            assert!(scroller.read_with(cx, |s, _| s.top_row_in_view()));
            let first = item_bounds(&scroller, 1, cx).expect("the first item in view");
            assert_eq!(f32::from(first.top()), 30.);
            prepend(&scroller, &heights, 3, cx);
            let moved = item_bounds(&scroller, 4, cx).expect("the item that was first");
            assert_eq!((f32::from(moved.top()), moved.size), (0., first.size), "working: {working}");
            assert_eq!(item_bounds(&scroller, 0, cx), None);
            assert!(!scroller.read_with(cx, |s, _| s.top_row_in_view()));
        }
    }

    fn top(item: usize, offset: f32) -> Top {
        Top { item, offset }
    }

    /// Rules 2 to 5, in list indices (`top_after_splice`).
    #[test]
    fn the_top_after_a_splice() {
        // a_splice_before_the_top_shifts_it_and_keeps_its_offset
        assert_eq!(top_after_splice(top(5, 12.), 1..3, 4), top(7, 12.));
        assert_eq!(top_after_splice(top(5, 12.), 5..5, 2), top(7, 12.), "an insert at the top's index goes before it");
        assert_eq!(top_after_splice(top(5, 12.), 0..2, 0), top(3, 12.));
        // a_splice_after_the_top_leaves_it
        assert_eq!(top_after_splice(top(5, 12.), 6..8, 1), top(5, 12.));
        assert_eq!(top_after_splice(top(5, 12.), 9..9, 3), top(5, 12.));
        // a_splice_that_replaces_the_top_keeps_its_item_and_offset
        assert_eq!(top_after_splice(top(5, 12.), 5..6, 1), top(5, 12.));
        assert_eq!(top_after_splice(top(5, 12.), 3..8, 6), top(5, 12.));
        assert_eq!(top_after_splice(top(0, 12.), 0..1, 1), top(0, 12.), "the top row replaced by itself");
        // a_splice_that_shortens_past_the_top_keeps_the_last_new_item
        assert_eq!(top_after_splice(top(6, 12.), 3..8, 2), top(4, 12.));
        // a_splice_that_removes_the_top_puts_the_next_item_at_the_top
        assert_eq!(top_after_splice(top(5, 12.), 4..6, 0), top(4, 0.));
        assert_eq!(top_after_splice(top(0, 12.), 0..1, 0), top(0, 0.));
    }

    /// Rules 7 and 8 (`settle_anchor`).
    #[test]
    fn settling_an_anchor() {
        // an_item_that_grew_needs_no_settling
        assert_eq!(super::settle_anchor(Anchor::Offset { item: 3, offset: 200. }, 600.), None);
        assert_eq!(super::settle_anchor(Anchor::Offset { item: 3, offset: 200. }, 200.5), None);
        // an_item_shrunk_under_its_offset_gives_the_top_to_the_next_item
        assert_eq!(super::settle_anchor(Anchor::Offset { item: 3, offset: 400. }, 100.), Some(top(4, 0.)));
        assert_eq!(super::settle_anchor(Anchor::Offset { item: 3, offset: 100. }, 100.), Some(top(4, 0.)));
        // a_fraction_settles_at_the_new_height
        assert_eq!(super::settle_anchor(Anchor::Fraction { item: 5, fraction: 0.4 }, 200.), Some(top(5, 80.)));
        assert_eq!(super::settle_anchor(Anchor::Fraction { item: 5, fraction: 0.4 }, 50.), Some(top(5, 20.)));
    }

    /// Rule 6, in the owner's indices (`inserts_at_start`).
    #[test]
    fn an_insert_at_the_start() {
        // only_an_insert_at_the_owners_first_item_counts
        assert!(super::inserts_at_start(&(0..0), 3));
        assert!(super::inserts_at_start(&(0..2), 5), "a replay that adds items");
        assert!(!super::inserts_at_start(&(0..3), 1), "a replay that shortens");
        assert!(!super::inserts_at_start(&(0..1), 1), "the first item replaced by itself");
        assert!(!super::inserts_at_start(&(4..4), 2), "an insert further on");
        assert!(!super::inserts_at_start(&(0..0), 0));
    }

    /// Twenty 50px items with item 3 `tall`, scrolled `into` px into item 3.
    fn away_in_a_tall_item(tall: f32, into: f32) -> (Entity<MessageScroller>, Rc<RefCell<Vec<f32>>>, &'static mut VisualTestContext) {
        let mut items = vec![50.; 20];
        items[3] = tall;
        let heights = Rc::new(RefCell::new(items));
        let (scroller, cx) = host(heights.clone());
        scroll_to(&scroller, ListOffset { item_ix: 3, offset_in_item: px(into) }, cx);
        (scroller, heights, cx)
    }

    /// The spec's "The item at the top grows" (rule 4): scrolled 200px into
    /// item 3, which is replaced by a taller one; its lines in view stay.
    #[test]
    fn a_top_item_that_grows_while_away_keeps_its_lines() {
        let (scroller, heights, cx) = away_in_a_tall_item(400., 200.);
        let before = item_bounds(&scroller, 3, cx).expect("item 3 at the top");
        assert_eq!(f32::from(before.top()), -200.);
        heights.borrow_mut()[3] = 600.;
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.splice(3..4, 1, cx)));
        cx.run_until_parked();
        let after = item_bounds(&scroller, 3, cx).expect("item 3 at the top");
        assert_eq!((f32::from(after.top()), f32::from(after.size.height)), (-200., 600.));
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::Away);
    }

    /// The spec's "The item at the top shrinks above the view" (rule 7):
    /// 400px into a 600px item, replaced by a 100px one; once the frames
    /// settle, the item after it is at the view's top.
    #[test]
    fn a_top_item_that_shrinks_under_the_view_gives_the_top_to_the_next() {
        let (scroller, heights, cx) = away_in_a_tall_item(600., 400.);
        heights.borrow_mut()[3] = 100.;
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.splice(3..4, 1, cx)));
        cx.run_until_parked();
        let next = item_bounds(&scroller, 4, cx).expect("item 4 in view");
        assert_eq!(f32::from(next.top()), 0.);
        let top = scroller.read_with(cx, |s, _| s.scroll_top());
        assert_eq!((top.item_ix, top.offset_in_item), (4, px(0.)));
    }

    /// The spec's "Items inserted at the start" (rule 6): following the end
    /// with the top row in view, a prepend makes the row's fact unknown
    /// until a frame shows it again.
    #[test]
    fn a_prepend_while_following_clears_the_top_row_until_a_frame_shows_it() {
        let heights = Rc::new(RefCell::new(vec![50.; 3]));
        let (scroller, seen, cx) = host_with_top(heights.clone());
        assert!(scroller.read_with(cx, |s, _| s.top_row_in_view()), "a short list shows its row");
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::AtEnd);
        heights.borrow_mut().insert(0, 50.);
        // Read before the test context draws the frame the splice asks for.
        let in_view = cx.update(|_, cx| {
            scroller.update(cx, |s, cx| {
                s.splice(0..0, 1, cx);
                s.top_row_in_view()
            })
        });
        assert!(!in_view, "unknown until a frame shows it");
        cx.run_until_parked();
        assert!(scroller.read_with(cx, |s, _| s.top_row_in_view()), "the frame shows it again");
        assert_eq!(*seen.borrow(), [true, true], "the owner hears it come into view again");
    }

    /// The spec's "Every item measured again" (rule 8): 40% into item 5,
    /// every height doubled and every item measured again; item 5 is at the
    /// top at the same fraction, and an item above has its new height once
    /// scrolled to.
    #[test]
    fn remeasuring_every_item_keeps_the_top_item_at_its_fraction() {
        let heights = Rc::new(RefCell::new(vec![100.; 20]));
        let (scroller, cx) = host(heights.clone());
        scroll_to(&scroller, ListOffset { item_ix: 5, offset_in_item: px(40.) }, cx);
        assert_eq!(item_bounds(&scroller, 5, cx).map(|b| f32::from(b.top())), Some(-40.));
        heights.borrow_mut().iter_mut().for_each(|h| *h *= 2.);
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.remeasure_all(cx)));
        cx.run_until_parked();
        let fifth = item_bounds(&scroller, 5, cx).expect("item 5 at the top");
        assert_eq!((f32::from(fifth.top()), f32::from(fifth.size.height)), (-80., 200.));
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::Away);
        scroll_to(&scroller, ListOffset { item_ix: 1, offset_in_item: px(0.) }, cx);
        assert_eq!(item_bounds(&scroller, 1, cx).map(|b| f32::from(b.size.height)), Some(200.));
    }

    /// Rule 8 while following: the end stays in view.
    #[test]
    fn remeasuring_while_following_keeps_the_end() {
        let heights = Rc::new(RefCell::new(vec![50.; 20]));
        let (scroller, cx) = host(heights.clone());
        heights.borrow_mut().iter_mut().for_each(|h| *h *= 2.);
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.remeasure_all(cx)));
        cx.run_until_parked();
        let last = item_bounds(&scroller, 19, cx).expect("the end in view");
        assert_eq!((f32::from(last.bottom()), f32::from(last.size.height)), (300., 100.));
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::AtEnd);
    }

    /// `reveal_plan`: whole in view, cut at either edge (taller than the
    /// view or not), or not drawn.
    #[test]
    fn an_item_drawn_whole_is_in_view() {
        assert_eq!(reveal_plan(Some((0., 50.)), (0., 300.)), Reveal::InView);
        assert_eq!(reveal_plan(Some((250., 300.)), (0., 300.)), Reveal::InView);
        assert_eq!(reveal_plan(Some((-0.4, 299.6)), (0., 300.)), Reveal::InView, "within half a pixel");
    }

    #[test]
    fn a_revealed_item_at_the_top_moves_its_end_to_the_bottom_when_it_fits() {
        assert_eq!(end_at_bottom(50., 300.), Some(250.));
        assert_eq!(end_at_bottom(300., 300.), None, "it fills the view");
        assert_eq!(end_at_bottom(400., 300.), None, "taller: its top stays");
    }

    #[test]
    fn an_item_cut_at_either_edge_or_undrawn_scrolls() {
        assert_eq!(reveal_plan(Some((-20., 30.)), (0., 300.)), Reveal::ToTop, "cut at the top");
        assert_eq!(reveal_plan(Some((280., 330.)), (0., 300.)), Reveal::By(30.), "cut at the bottom: the least distance");
        assert_eq!(reveal_plan(Some((200., 600.)), (0., 300.)), Reveal::ToTop, "taller than the view: its top");
        assert_eq!(reveal_plan(Some((-100., 400.)), (0., 300.)), Reveal::ToTop);
        assert_eq!(reveal_plan(None, (0., 300.)), Reveal::Undrawn);
    }

    fn reveal(scroller: &Entity<MessageScroller>, ix: usize, cx: &mut VisualTestContext) {
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.reveal(ix, cx)));
        cx.run_until_parked();
    }

    /// The spec's "Above the view": at the end, revealing an item above
    /// puts its top at the view's top, and the scroll button shows.
    #[test]
    fn revealing_an_item_above_the_view_puts_its_top_at_the_top_and_shows_the_button() {
        let heights = Rc::new(RefCell::new(vec![50.; 20]));
        let (scroller, cx) = host(heights);
        assert_eq!(item_bounds(&scroller, 5, cx), None, "item 5 isn't drawn at the end");
        reveal(&scroller, 5, cx);
        assert_eq!(item_bounds(&scroller, 5, cx).map(|b| f32::from(b.top())), Some(0.));
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::Away, "the button shows while away");
    }

    /// Revealing an item below the view that no frame has measured yet puts
    /// its end at the view's bottom (the least distance), over two frames,
    /// and the owner hears what is in view only once it has settled.
    #[test]
    fn revealing_an_unmeasured_item_below_the_view_puts_its_end_at_the_bottom() {
        let mut app = test_support::app();
        let seen: Rc<RefCell<Vec<Range<usize>>>> = Rc::default();
        let told = seen.clone();
        let (host, cx) = app.add_window_view(move |_, cx| {
            let told = told.clone();
            let scroller = cx.new(|cx| {
                MessageScroller::new(40, move |_, _, _| div().h(px(50.)).w_full().into_any_element(), cx)
                    .on_items_view(move |range, _| told.borrow_mut().push(range))
            });
            Host { scroller }
        });
        let scroller = host.read_with(cx, |host, _| host.scroller.clone());
        let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
        cx.run_until_parked();
        scroll_to(&scroller, ListOffset { item_ix: 0, offset_in_item: px(0.) }, cx);
        seen.borrow_mut().clear();
        reveal(&scroller, 20, cx);
        assert_eq!(item_bounds(&scroller, 20, cx).map(|b| f32::from(b.bottom())), Some(300.));
        assert_eq!(seen.borrow().as_slice(), std::slice::from_ref(&(15..21)), "told once, where it settled");
    }

    /// The spec's "Already in view": nothing moves.
    #[test]
    fn revealing_an_item_in_view_moves_nothing() {
        let heights = Rc::new(RefCell::new(vec![50.; 20]));
        let (scroller, cx) = host(heights);
        let before = item_bounds(&scroller, 16, cx).expect("in view at the end");
        reveal(&scroller, 16, cx);
        assert_eq!(item_bounds(&scroller, 16, cx), Some(before));
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::AtEnd);
    }

    /// The spec's "The last item": away, revealing the last item shows its
    /// end at the view's bottom and follows the end again.
    #[test]
    fn revealing_the_last_item_while_away_follows_the_end_again() {
        let heights = Rc::new(RefCell::new(vec![50.; 20]));
        let (scroller, cx) = host(heights);
        scroll_to(&scroller, ListOffset { item_ix: 5, offset_in_item: px(0.) }, cx);
        assert_eq!(item_bounds(&scroller, 19, cx), None);
        reveal(&scroller, 19, cx);
        redraw(&scroller, cx);
        assert_eq!(item_bounds(&scroller, 19, cx).map(|b| f32::from(b.bottom())), Some(300.));
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::AtEnd);
    }

    /// Following (the list keeps no position, so gpui would read the end as
    /// the top), revealing an item cut at the view's top works from what
    /// the last frame showed: its top goes to the view's top.
    #[test]
    fn revealing_while_following_reads_the_last_frame_not_the_end() {
        let heights = Rc::new(RefCell::new(vec![70.; 20]));
        let (scroller, cx) = host(heights);
        let cut = item_bounds(&scroller, 15, cx).expect("item 15 cut at the top");
        assert_eq!(f32::from(cut.top()), -50.);
        reveal(&scroller, 15, cx);
        assert_eq!(item_bounds(&scroller, 15, cx).map(|b| f32::from(b.top())), Some(0.));
        assert_eq!(scroller.read_with(cx, |s, _| s.follow()), Follow::Away);
    }

    /// `on_items_view`: told the owner's items in view after a frame that
    /// changed them, and not after one that didn't.
    #[test]
    fn the_owner_hears_the_items_in_view_after_a_frame_that_changed_them() {
        let mut app = test_support::app();
        let heights = Rc::new(RefCell::new(vec![50.; 20]));
        let seen: Rc<RefCell<Vec<Range<usize>>>> = Rc::default();
        let told = seen.clone();
        let (host, cx) = app.add_window_view(move |_, cx| {
            let heights = heights.clone();
            let told = told.clone();
            let scroller = cx.new(|cx| {
                MessageScroller::new(20, move |ix, _, _| div().h(px(heights.borrow()[ix])).w_full().into_any_element(), cx)
                    .on_items_view(move |range, _| told.borrow_mut().push(range))
            });
            Host { scroller }
        });
        let scroller = host.read_with(cx, |host, _| host.scroller.clone());
        let cx: &'static mut VisualTestContext = Box::leak(Box::new(cx.clone()));
        cx.run_until_parked();
        assert_eq!(seen.borrow().as_slice(), std::slice::from_ref(&(14..20)));
        redraw(&scroller, cx);
        assert_eq!(seen.borrow().len(), 1, "the same items: nothing to tell");
        scroll_to(&scroller, ListOffset { item_ix: 3, offset_in_item: px(25.) }, cx);
        assert_eq!(*seen.borrow(), [14..20, 3..10]);
    }

    /// Task 5.2: a page up from the first item's top brings the top row
    /// into view, and the owner is told when it comes and goes.
    #[test]
    fn a_page_up_reaches_the_top_row() {
        let heights = Rc::new(RefCell::new(vec![50.; 20]));
        let (scroller, seen, cx) = host_with_top(heights);
        scroll_to(&scroller, ListOffset { item_ix: 1, offset_in_item: px(0.) }, cx);
        assert!(!scroller.read_with(cx, |s, _| s.top_row_in_view()));
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.scroll_page(PageDirection::Up, cx)));
        redraw(&scroller, cx);
        assert!(scroller.read_with(cx, |s, _| s.top_row_in_view()));
        assert_eq!(item_bounds(&scroller, 0, cx).map(|b| f32::from(b.top())), Some(0.));
        // A page down takes it out of view again; hiding it takes it out
        // of the list.
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.scroll_page(PageDirection::Down, cx)));
        redraw(&scroller, cx);
        assert!(!scroller.read_with(cx, |s, _| s.top_row_in_view()));
        assert_eq!(*seen.borrow(), [true, false]);
        cx.update(|_, cx| scroller.update(cx, |s, cx| s.show_top_row(false, cx)));
        redraw(&scroller, cx);
        assert_eq!(scroller.read_with(cx, |s, _| (s.item_count(), s.state.item_count())), (20, 20));
    }
}
