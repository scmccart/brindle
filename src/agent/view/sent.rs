//! Files an agent sent, in an agent zone (OpenSpec change
//! `agents-mcp-server`, decisions 9 and 14): a line saying how many, the
//! caption under it, and a row for each file on shadcn's Attachment (`sm`),
//! with its name and size. Where a remote's file is, and why one isn't
//! shown, may be long, so it is a muted line under the attachment.
//!
//! A press on a row (or an assistive technology's click, which gpui turns
//! into a press at the row's centre) shows the file selected in its folder,
//! and nothing else: a remote's file, whose row names the host and the path
//! there, once the server's copy is downloaded. It never opens the file, runs
//! it, or reads it. A file that can't be shown has the error state and says
//! why. A picture is a thumbnail, which opens the image view, and what a row
//! says under its name is its tooltip (OpenSpec change `agents-sent-files`).
//!
//! What the rows say is the model's ([`crate::agent::model::sent`]), what a
//! press found included, and the press is the agent's
//! ([`crate::agent::Agent::show_sent`]); this only draws them.

use std::sync::Arc;

use gpui::{
    App, Context, ElementId, FocusHandle, InteractiveElement as _, IntoElement as _, Keystroke, ParentElement as _, SharedString, Styled as _,
    WeakEntity, Window, div,
};

use brindle_ui::a11y::{Role, Semantic as _, Semantics};
use brindle_ui::{
    Attachment, AttachmentSize, AttachmentState, ChatInset, HitTargetExt as _, Icon, ImageView, ImageViewFocus, ImageViewState, Marker,
    Thumbnail, ThumbnailState, TooltipFor as _, chat_inset, loaded_share,
};

use super::{AgentView, FocusStops as _, hit_name, item_padding};
use crate::actions::AgentOpenSentImage;
use crate::agent::model::pictures::{Thumbnail as Progress, ViewGone};
use crate::agent::model::sent::{ImageFactState, Looked, SentItem};
use crate::agent::model::{Block, Direction, Which, more_lines_words, sent, size};
use crate::agent::transcript::{EntryId, SentFiles};
use crate::pointer_hook::{AgentHit, AgentStop, ImagePart};

/// The image view's focus handles, and where focus goes back to.
pub(super) struct ImageFocus {
    pub panel: FocusHandle,
    pub previous: FocusHandle,
    pub next: FocusHandle,
    pub show: FocusHandle,
    pub close: FocusHandle,
    /// What had focus when the view opened.
    pub back: Option<FocusHandle>,
}

impl ImageFocus {
    pub fn new(cx: &mut Context<AgentView>) -> Self {
        Self {
            panel: cx.focus_handle(),
            previous: cx.focus_handle(),
            next: cx.focus_handle(),
            show: cx.focus_handle(),
            close: cx.focus_handle(),
            back: None,
        }
    }

    fn handles(&self) -> [&FocusHandle; 5] {
        [&self.panel, &self.previous, &self.next, &self.show, &self.close]
    }
}

impl AgentView {
    /// The view's stops while it is open: the buttons that aren't disabled,
    /// in the order they are drawn.
    pub(super) fn image_stops(&self, cx: &App) -> Option<Vec<FocusHandle>> {
        let image = self.agent.read(cx).model().image()?;
        let mut stops = Vec::new();
        stops.extend((image.at > 1).then(|| self.image.previous.clone()));
        stops.extend((image.at < image.of).then(|| self.image.next.clone()));
        stops.push(self.image.show.clone());
        stops.push(self.image.close.clone());
        Some(stops)
    }

    /// The view's part that has focus, as the focus line words it.
    pub(super) fn image_stop(&self, window: &Window) -> Option<AgentStop> {
        let focus = &self.image;
        [
            (&focus.close, Some(ImagePart::Close)),
            (&focus.show, Some(ImagePart::Show)),
            (&focus.next, Some(ImagePart::Next)),
            (&focus.previous, Some(ImagePart::Previous)),
            (&focus.panel, None),
        ]
        .into_iter()
        .find(|(handle, _)| handle.is_focused(window))
        .map(|(_, part)| AgentStop::ImageView(part))
    }

    /// A press on thumbnail `index` of entry `entry`: the view opens, focus
    /// going into it and back, on closing, to what had it.
    fn open_picture(&mut self, entry: EntryId, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        // One that takes the place of another keeps what had focus before.
        let back = match self.agent.read(cx).model().image() {
            Some(_) => self.image.back.take(),
            None => window.focused(cx),
        };
        self.agent.update(cx, |agent, cx| agent.open_image(entry, index, cx));
        if self.agent.read(cx).model().image().is_some() {
            self.image.back = back;
            window.focus(&self.image.panel, cx);
            self.request_guard.view_is(ViewGone::Known);
        }
        cx.notify();
    }

    /// `agent_open_sent_image`, the keyboard's way to the pictures: the newest
    /// one of the conversation shown opens, and the arrows reach the rest.
    pub(super) fn open_newest_picture(&mut self, _: &AgentOpenSentImage, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((entry, index)) = self.agent.read(cx).model().newest_image() {
            self.open_picture(entry, index, window, cx);
        }
    }

    /// Previous or next: focus stays where it is, or goes to the panel when
    /// it was on the button that has just been disabled.
    fn step_picture(&mut self, direction: Direction, window: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| agent.step_image(direction, cx));
        let stops = self.image_stops(cx).unwrap_or_default();
        if !stops.iter().any(|stop| stop.is_focused(window)) {
            window.focus(&self.image.panel, cx);
        }
        cx.notify();
    }

    /// Show in Folder, which is a press on the file's row.
    fn show_picture(&mut self, cx: &mut Context<Self>) {
        let agent = self.agent.read(cx);
        let Some(at) = agent.model().image_facts(&agent.sent_place()).and_then(|facts| facts.show) else { return };
        self.agent.update(cx, |agent, cx| agent.show_sent(at, sent::ShownBy::Row, cx));
        cx.notify();
    }

    /// Escape, the close button or a press outside the picture.
    fn close_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.agent.update(cx, |agent, cx| {
            agent.close_sheet(cx);
            agent.drive_sent(cx);
        });
        self.leave_picture(ViewGone::Known, window, cx);
        cx.notify();
    }

    /// The zone may have closed the view by itself: its image left, or a
    /// request came. The keys go back to the conversation, which takes none
    /// that was meant for the picture ([`Self::holds_back_key`]).
    pub(super) fn picture_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A sheet in its place is something the person opened.
        let gone = if self.sheet_open(cx) { ViewGone::Known } else { ViewGone::Undrawn };
        self.leave_picture(gone, window, cx);
    }

    /// The view is closed, as `gone` says, and had the keys: focus goes back
    /// to what had it, else to the prompt, and never to a request's button
    /// that the person didn't just leave.
    fn leave_picture(&mut self, gone: ViewGone, window: &mut Window, cx: &mut Context<Self>) {
        if self.agent.read(cx).model().image().is_some() || !self.image.handles().into_iter().any(|handle| handle.contains_focused(window, cx)) {
            return;
        }
        self.request_guard.view_is(gone);
        let stops = self.stops(cx);
        let back = self.image.back.take();
        let takes = |back: &FocusHandle| stops.contains(back) && (gone == ViewGone::Known || self.request_item(back, cx).is_none());
        let back = back.filter(takes).unwrap_or_else(|| self.home_focus(cx));
        window.focus(&back, cx);
    }

    /// Whether `key` was meant for the picture that Brindle just closed, and
    /// so does nothing. Only a key that this zone would take: another one's,
    /// or the palette's, is theirs.
    pub(super) fn holds_back_key(&self, key: &Keystroke, window: &Window, cx: &App) -> bool {
        self.request_guard.holds_back_key(key, cx) && window.focused(cx).is_some_and(|focused| self.stops(cx).contains(&focused))
    }

    /// The thumbnails in view of list `which`, and near there, are read: when
    /// its view moved, and when what is in it changed or it shows again,
    /// which its scroller doesn't tell as long as the same items are drawn.
    pub(super) fn look_at_pictures(&mut self, which: Which, looked: Looked, cx: &mut Context<Self>) {
        let in_view = self.in_view.of(which);
        self.agent.update(cx, |agent, cx| agent.pictures_in_view(which, in_view, looked, cx));
    }
}

/// The image view over the zone, while it is open.
pub(super) fn image_view(this: &AgentView, cx: &mut Context<AgentView>) -> Option<ImageView> {
    let agent = this.agent.read(cx);
    let facts = agent.model().image_facts(&agent.sent_place())?;
    let state = match facts.state {
        ImageFactState::Loading { got, total } => ImageViewState::Loading {
            share: loaded_share(got, total),
            words: total.map(|total| format!("{} of {}", size(got), size(total))).unwrap_or_default().into(),
        },
        ImageFactState::Decoding => ImageViewState::Decoding,
        ImageFactState::Shown => match agent.image_pixels() {
            Some(pixels) => ImageViewState::Shown(pixels.into()),
            None => ImageViewState::Decoding,
        },
        ImageFactState::Failed(why) => ImageViewState::Failed(why.into()),
    };
    let focus = ImageViewFocus {
        panel: this.image.panel.clone(),
        previous: this.image.previous.clone(),
        next: this.image.next.clone(),
        show: this.image.show.clone(),
        close: this.image.close.clone(),
    };
    let view = cx.weak_entity();
    let (previous, next, show, close) = (view.clone(), view.clone(), view.clone(), view);
    let part = |part| hit_name(AgentStop::ImageView(Some(part)));
    let mut image = ImageView::new("agent-image-view", facts.name, state)
        .tip(facts.tip)
        .place(facts.at, facts.of)
        .ends(facts.at > 1, facts.at < facts.of)
        .focus(focus)
        .hit_targets([part(ImagePart::Previous), part(ImagePart::Next), part(ImagePart::Show), part(ImagePart::Close)])
        .on_previous(move |window, cx| {
            previous.update(cx, |view, cx| view.step_picture(Direction::Previous, window, cx)).ok();
        })
        .on_next(move |window, cx| {
            next.update(cx, |view, cx| view.step_picture(Direction::Next, window, cx)).ok();
        })
        .on_close(move |window, cx| {
            close.update(cx, |view, cx| view.close_picture(window, cx)).ok();
        });
    if facts.show.is_some() {
        image = image.on_show(move |_, cx| {
            show.update(cx, |view, cx| view.show_picture(cx)).ok();
        });
    }
    if let Some((words, failed)) = facts.note {
        image = image.note(words, failed);
    }
    Some(image)
}

/// The sent-files entry `block` of list `which` as the conversation draws it.
pub(super) fn element(
    this: &AgentView,
    view: &WeakEntity<AgentView>,
    which: Which,
    block: &Block,
    caption: Option<&SharedString>,
    files: &Arc<SentFiles>,
    cx: &App,
) -> gpui::AnyElement {
    let entry = block.entry;
    let agent = this.agent.read(cx);
    let model = agent.model();
    let items = model.sent_items(which, entry, files, &agent.sent_place());
    let (top, bottom) = item_padding(block);
    let id = |what: &str, index: usize| ElementId::Name(format!("agent-sent-{what}-{}-{index}", entry.0).into());
    let heading = sent::heading(files);
    // Pictures that follow one another are one wrapping row of tiles.
    let mut elements: Vec<gpui::AnyElement> = Vec::new();
    let mut tiles: Vec<gpui::AnyElement> = Vec::new();
    let flush = |tiles: &mut Vec<gpui::AnyElement>, elements: &mut Vec<gpui::AnyElement>| {
        if !tiles.is_empty() {
            elements.push(div().flex().flex_wrap().items_start().gap_2().children(std::mem::take(tiles)).into_any_element());
        }
    };
    for item in items {
        let row = match item {
            SentItem::Picture(tile) => {
                let state = match tile.thumbnail {
                    Progress::Waiting => ThumbnailState::Waiting,
                    Progress::Loading => ThumbnailState::Loading,
                    Progress::Shown => match agent.thumbnail_pixels(&tile.copy) {
                        Some(pixels) => ThumbnailState::Shown(pixels.into()),
                        None => ThumbnailState::Loading,
                    },
                    Progress::Failed => ThumbnailState::Failed,
                };
                let view = view.clone();
                let index = tile.index;
                let thumbnail = Thumbnail::new(id("thumbnail", index), tile.name, tile.size, state).tip(tile.tip).on_press(move |window, cx| {
                    view.update(cx, |view, cx| view.open_picture(entry, index, window, cx)).ok();
                });
                tiles.push(div().child(thumbnail).hit_target(hit_name(AgentHit::Sent(entry.0, index))).into_any_element());
                continue;
            }
            SentItem::File(row) => row,
        };
        flush(&mut tiles, &mut elements);
        elements.push(file_row(this, which, entry, row, &id, model));
    }
    flush(&mut tiles, &mut elements);
    let caption = caption.into_iter().flat_map(|caption| {
        let (shown, more) = sent::caption(caption);
        let shown = Marker::new(shown.to_string()).debug_selector("agent-sent-caption");
        std::iter::once(shown).chain((more > 0).then(|| Marker::new(more_lines_words(more)).debug_selector("agent-sent-more")))
    });
    chat_inset(ChatInset::Item { top, bottom })
        .child(
            div()
                .debug_selector(|| "agent-sent".into())
                .flex()
                .flex_col()
                .gap_1()
                .child(Marker::new(heading).icon(Icon::FileText).debug_selector("agent-sent-heading"))
                .children(caption)
                .children(elements),
        )
        .into_any_element()
}

/// A file that isn't drawn as a picture: its row.
fn file_row(
    this: &AgentView,
    which: Which,
    entry: EntryId,
    row: sent::SentRow,
    id: &dyn Fn(&str, usize) -> ElementId,
    model: &crate::agent::model::ChatModel,
) -> gpui::AnyElement {
    {
        let mut attachment = Attachment::new(id("row", row.index), Icon::FileText, row.name.clone()).size(AttachmentSize::Sm);
        if let Some(description) = row.description.clone() {
            attachment = attachment.description(description);
        }
        if row.error {
            attachment = attachment.state(AttachmentState::Error);
        }
        if let Some(at) = model.sent_at(which, entry, &row) {
            let agent = this.agent.downgrade();
            attachment = attachment.on_press(move |_, cx| {
                let at = at.clone();
                agent.update(cx, |agent, cx| agent.show_sent(at, sent::ShownBy::Row, cx)).ok();
            });
        }
        // The attachment is narrow and keeps its description whole, so a
        // text that may be long is a line of its own, as wide as the
        // conversation. A marker has no node, so the line is given one.
        let under = row.under.map(|under| {
            div()
                .id(id("under", row.index))
                .semantics(&Semantics::new(Role::Group).name(under.clone()))
                .w_full()
                .min_w_0()
                .child(Marker::new(under).truncate().debug_selector("agent-sent-under"))
        });
        div()
            .id(id("tip", row.index))
            .debug_selector(|| "agent-sent-row".into())
            .flex()
            .flex_col()
            .items_start()
            .max_w_full()
            .min_w_0()
            .tooltip_for(SharedString::from(row.tip), None)
            .child(div().flex().max_w_full().child(attachment).hit_target(hit_name(AgentHit::Sent(entry.0, row.index))))
            .children(under)
            .into_any_element()
    }
}
