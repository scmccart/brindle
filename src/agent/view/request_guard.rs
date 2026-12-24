//! Holding back a pointer press on a permission request that only just came
//! under the pointer (OpenSpec change `agents-moved-request-guard`): the
//! shell around [`RequestPlaces`], which decides. It gathers where a frame
//! paints the pending requests' buttons, hands the frame over once it is
//! painted, and reads the executor's clock for both a frame and a press.
//!
//! It does the same for a key meant for the image view, which a request
//! closes ([`ViewGone`], OpenSpec change `agents-sent-files`).

use std::cell::RefCell;
use std::rc::Rc;

use brindle_ui::{Confirmation, ItemKey};
use gpui::{App, Canvas, Keystroke, Pixels, Point, canvas};

use crate::agent::model::pictures::ViewGone;
use crate::agent::model::{Placed, RequestButton, RequestKey, RequestPlaces, Viewed};

/// One zone's guard, shared with what a frame draws.
#[derive(Clone, Default)]
pub struct RequestGuard(Rc<RefCell<Guarded>>);

/// The guard and the request it is to watch, for the element that draws it.
pub type Guarding<'a> = (&'a RequestGuard, RequestKey);

#[derive(Default)]
struct Guarded {
    places: RequestPlaces,
    /// The frame being painted.
    painted: Vec<Placed>,
    view: ViewGone,
}

impl RequestGuard {
    /// Forgets the frame before: called as the zone starts to render.
    pub fn begin(&self) {
        self.0.borrow_mut().painted.clear();
    }

    /// `confirmation` of pending request `request`, its buttons recorded as
    /// they are painted and guarded as they are pressed.
    pub fn over(&self, confirmation: Confirmation, request: RequestKey) -> Confirmation {
        let (painted, pressed) = (self.clone(), self.clone());
        confirmation
            .on_placed(move |key: &ItemKey, bounds| {
                let button = RequestButton { request, option: key.as_str().to_string().into() };
                painted.0.borrow_mut().painted.push(Placed { button, bounds });
            })
            .holds_back(move |at, cx| pressed.holds_back(at, cx))
    }

    /// Hands the frame over once all of the zone is painted: draw it last.
    /// `waiting` are the requests pending in the conversation shown, in
    /// view or not, and `scrolls` its scroller's count.
    pub fn end(&self, waiting: Vec<RequestKey>, scrolls: u64, covered: bool) -> Canvas<()> {
        let guard = self.clone();
        canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                let viewed = Viewed { scrolls, window: window.viewport_size() };
                let mut guarded = guard.0.borrow_mut();
                // Buttons that something covers are not in place: the frame
                // has none, so the half second starts when they are shown.
                let painted = std::mem::take(&mut guarded.painted);
                let painted = if covered { Vec::new() } else { painted };
                let now = cx.background_executor().now();
                guarded.places.drawn(painted, waiting, viewed, now);
                guarded.view.drawn(now);
            },
        )
    }

    /// Whether a press at `at` lands on a request's button and is held back.
    pub fn holds_back(&self, at: Point<Pixels>, cx: &App) -> bool {
        self.0.borrow().places.holds_back(at, cx.background_executor().now())
    }

    /// The image view opened, or closed as `gone` says.
    pub fn view_is(&self, gone: ViewGone) {
        self.0.borrow_mut().view = gone;
    }

    /// Whether `key` was meant for the image view that Brindle closed.
    pub fn holds_back_key(&self, key: &Keystroke, cx: &App) -> bool {
        self.0.borrow().view.holds_back(key, cx.background_executor().now())
    }
}
