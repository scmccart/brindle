//! An enter pressed while a prompt waits for the server's answer (OpenSpec
//! change `agents-enter-while-sending`): what the input held then, kept
//! behind the prompt ahead and judged as an enter once that one is taken.

use crate::agent::transcript::AgentState;

use super::ChatModel;
use super::attach::{Attached, Outgoing};
use super::phase::{AgentPhase, PromptStatus, SessionLife};
use super::prompt::{ALREADY_QUEUED, Early, Submit, Why};

/// The remembered enter: a snapshot, so what is typed, pasted or attached
/// after it is the next prompt's. It holds only while all of it is still in
/// the input: an edit inside its text ([`ChatModel::entered_text`]), or one
/// of its attachments removed, takes it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Behind {
    out: Outgoing,
    /// Its attachments, the prompt ahead's left out.
    attached: Vec<Attached>,
    ahead: Ahead,
}

/// What is known of the prompt ahead. Only its being taken lets the enter
/// go, so an end nobody thought of forgets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ahead {
    Waiting,
    Taken,
}

impl ChatModel {
    /// Whether an enter now is one behind a prompt that waits for its
    /// answer, uploads included.
    pub(super) fn ahead_waits(&self) -> bool {
        match self.prompt_status() {
            PromptStatus::Submitted | PromptStatus::Sending { .. } => true,
            PromptStatus::Starting => self.waits_for_answer(),
            PromptStatus::Ready | PromptStatus::Streaming | PromptStatus::Disabled(_) => false,
        }
    }

    fn waits_for_answer(&self) -> bool {
        self.in_flight() || self.sending().is_some()
    }

    /// Whether a live agent's prompt waits for its answer, uploads included
    /// and the link down or up: closing or clearing would stop it. Only the
    /// question asked before those reads it, never the status shown.
    pub(super) fn prompt_on_its_way(&self) -> bool {
        match self.session.phase() {
            AgentPhase::Live(AgentState::Starting { .. } | AgentState::Ready { .. }) => {
                self.session.life() == SessionLife::Open && self.waits_for_answer()
            }
            AgentPhase::Connecting
            | AgentPhase::NotStarted(_)
            | AgentPhase::Lost { .. }
            | AgentPhase::Broken { .. }
            | AgentPhase::Live(
                AgentState::Choosing { .. }
                | AgentState::LoggingIn { .. }
                | AgentState::LoginRequired { .. }
                | AgentState::Failed { .. }
                | AgentState::Exited { .. }
                | AgentState::Lost { .. },
            ) => false,
        }
    }

    /// Whether the prompt an enter now would be behind was typed: its text
    /// is still in the input, and the enter is for the rest. The input alone
    /// can't say, for a refused prompt's text is the person's again.
    pub fn typed_ahead(&self) -> bool {
        self.ahead_waits() && (self.sending().is_some() || self.ledger.typed_in_flight())
    }

    /// Whether an enter is remembered.
    pub fn enter_behind(&self) -> bool {
        self.behind.is_some()
    }

    /// An enter with `out` behind the prompt that waits: remembered, once.
    /// The attachments of a typed prompt ahead go with that one, and a
    /// marker of theirs still in `out` is dropped, so nothing goes twice and
    /// nothing goes empty. Another says what one behind a held prompt does.
    pub(super) fn enter_while_waiting(&mut self, mut out: Outgoing) -> Submit {
        if self.behind.is_some() {
            self.refusal = Some(ALREADY_QUEUED.into());
            return Submit::Nothing(Why::AlreadyQueued);
        }
        let ahead = if self.typed_ahead() { self.outbox.carried() } else { &[] };
        let goes = |attached: &&Attached| {
            !ahead.iter().any(|ahead| ahead.key == attached.key)
                && attached.draft.marker().is_none_or(|marker| out.marks.iter().any(|mark| mark.marker == marker))
        };
        let attached: Vec<Attached> = self.attachments().iter().filter(goes).cloned().collect();
        out.marks.retain(|mark| attached.iter().any(|attached| attached.draft.marker() == Some(mark.marker)));
        if out.text.trim().is_empty() && out.marks.is_empty() {
            return Submit::Nothing(Why::Blank);
        }
        self.refusal = None;
        self.behind = Some(Behind { out, attached, ahead: Ahead::Waiting });
        Submit::Behind
    }

    /// The remembered enter once nothing is ahead of it: what it does now,
    /// as an enter pressed now with what the input held then. `None` with
    /// none, while a prompt waits, and when the one ahead wasn't taken,
    /// which forgets it.
    pub fn release(&mut self) -> Option<Submit> {
        if self.waits_for_answer() {
            return None;
        }
        match self.behind.as_ref()?.ahead {
            Ahead::Taken => {
                let Behind { out, attached, .. } = self.behind.take()?;
                Some(self.enter(out, Some(attached), false))
            }
            Ahead::Waiting => {
                self.forget_enter();
                None
            }
        }
    }

    /// Forgets the remembered enter, its text and attachments staying in
    /// the input, and what another said of it: whether there was one.
    pub fn forget_enter(&mut self) -> bool {
        let forgot = self.behind.take().is_some();
        if forgot && self.refusal.as_deref() == Some(ALREADY_QUEUED) {
            self.refusal = None;
        }
        forgot
    }

    /// The input changed, the text of the remembered enter `whole` in it or
    /// edited: an enter holds only while what was entered is still there.
    /// Whether that forgot it.
    pub fn entered_text(&mut self, whole: bool) -> bool {
        !whole && self.forget_enter()
    }

    /// Attachments went from the row: with one of the remembered enter's
    /// gone, the enter is forgotten, as for an edit of its text.
    pub(super) fn attachments_went(&mut self) {
        let left = self.attachments();
        let whole = |behind: &Behind| behind.attached.iter().all(|entered| left.iter().any(|left| left.key == entered.key));
        if self.behind.as_ref().is_some_and(|behind| !whole(behind)) {
            self.forget_enter();
        }
    }

    /// A prompt that was ahead was taken.
    pub(super) fn ahead_taken(&mut self) {
        if let Some(behind) = &mut self.behind {
            behind.ahead = Ahead::Taken;
        }
    }

    /// The prompt ahead was refused, which forgot an enter. One held again
    /// keeps its place, so an enter then says that a prompt is queued.
    pub(super) fn said_if_held_again(&mut self) {
        match self.early {
            Early::Launch(_) | Early::Typed(_) => self.refusal = Some(ALREADY_QUEUED.into()),
            Early::None | Early::Handed(_) | Early::Queued(_) => {}
        }
    }

    /// The agent may have stopped taking prompts: an enter is never kept
    /// past that, to go long after it was pressed.
    pub(super) fn drop_enter_if_disabled(&mut self) {
        if self.behind.is_some() && matches!(self.prompt_status(), PromptStatus::Disabled(_)) {
            self.forget_enter();
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::client::{PromptAttachment, UploadKind};
    use brindle_ui::TOKEN_CHAR;

    use crate::agent::close::AgentBusy;
    use crate::agent::commands::ZoneRun;
    use crate::agent::transcript::{Event, LoginKind, LoginMethod, Slot};

    use super::super::attach::{Draft, SendStep};
    use super::super::harness::*;
    use super::super::*;
    use super::*;

    /// A ready zone that sent `one`, whose answer is request 1.
    fn sent_one() -> Zone {
        let mut zone = Zone::ready();
        assert_eq!(zone.model.submit("one", false), Submit::Send("one".into()));
        sends(&mut zone, "one", 1);
        zone
    }

    /// The shell's part of a send with nothing to upload: the attachments
    /// `text` went with.
    fn sends(zone: &mut Zone, text: &str, request: RequestId) -> Vec<PromptAttachment> {
        let SendStep::Prompt { text: sent, attachments } = zone.model.start_send(text) else { panic!("an upload") };
        assert_eq!(sent, text);
        zone.model.sent(request, zone.model.sent_prompt(text, false));
        attachments
    }

    /// Enter with `two`, remembered.
    fn then_two(zone: &mut Zone) {
        assert_eq!(zone.model.submit("two", false), Submit::Behind);
        assert_eq!(zone.model.refusal(), None);
        assert_eq!(zone.model.release(), None, "the first still waits");
    }

    fn login_required() -> Event {
        let method = LoginMethod { id: "a".into(), name: "A".into(), description: None, kind: LoginKind::Agent };
        agent_state(AgentState::LoginRequired { message: "log in".into(), methods: vec![method] })
    }

    fn failed(why: &str) -> ReplyError {
        ReplyError::Failed(why.into())
    }

    #[test]
    fn an_enter_behind_a_prompt_goes_once_that_one_is_taken() {
        // No turn: the next prompt.
        let mut zone = sent_one();
        then_two(&mut zone);
        assert_eq!(zone.model.replied(1, Ok(())), Replied::Taken);
        assert_eq!(zone.model.release(), Some(Submit::Send("two".into())));
        assert_eq!(zone.model.release(), None, "once");

        // During the turn: the server queues it.
        let mut zone = sent_one();
        zone.feed(&[turn(TurnState::Working)]);
        assert_eq!(zone.model.prompt_status(), PromptStatus::Submitted);
        then_two(&mut zone);
        zone.model.replied(1, Ok(()));
        assert_eq!(zone.model.prompt_status(), PromptStatus::Streaming);
        assert_eq!(zone.model.release(), Some(Submit::Send("two".into())));

        // The first took the slot.
        let mut zone = Zone::ready();
        zone.feed(&[turn(TurnState::Working)]);
        zone.model.submit("one", false);
        sends(&mut zone, "one", 1);
        then_two(&mut zone);
        zone.feed(&[queue(waiting())]);
        zone.model.replied(1, Ok(()));
        assert_eq!(zone.model.release(), Some(Submit::Nothing(Why::AlreadyQueued)));
        assert_eq!(zone.model.refusal(), Some(ALREADY_QUEUED));
        zone.feed(&[queue(Slot::Empty)]);
        assert_eq!(zone.model.release(), None, "it stays in the input for good");
    }

    /// While the agent starts too, where a prompt sent holds the slot.
    #[test]
    fn an_enter_behind_a_prompt_sent_while_the_agent_starts() {
        let mut zone = Zone::new(None);
        zone.feed(&[agent_state(AgentState::starting())]);
        zone.model.submit("one", false);
        sends(&mut zone, "one", 1);
        then_two(&mut zone);
        zone.feed(&[queue(waiting())]);
        zone.model.replied(1, Ok(()));
        assert_eq!(zone.model.release(), Some(Submit::Nothing(Why::AlreadyQueued)));

        // The agent was ready by the answer, and the first is its turn.
        let mut zone = Zone::new(None);
        zone.feed(&[agent_state(AgentState::starting())]);
        zone.model.submit("one", false);
        sends(&mut zone, "one", 1);
        then_two(&mut zone);
        zone.feed(&[ready(), turn(TurnState::Working)]);
        zone.model.replied(1, Ok(()));
        assert_eq!(zone.model.release(), Some(Submit::Send("two".into())));
    }

    #[test]
    fn one_enter_is_remembered_and_a_blank_or_composing_one_isnt() {
        let mut zone = sent_one();
        assert_eq!(zone.model.submit("", false), Submit::Nothing(Why::Blank), "enter twice on one text");
        assert_eq!(zone.model.submit(" \n", false), Submit::Nothing(Why::Blank));
        assert_eq!(zone.model.submit("two", true), Submit::Nothing(Why::Composing));
        assert!(!zone.model.enter_behind());
        then_two(&mut zone);
        assert_eq!(zone.model.submit("two and three", false), Submit::Nothing(Why::AlreadyQueued));
        assert_eq!(zone.model.refusal(), Some(ALREADY_QUEUED), "as behind a held prompt");
        // An empty slot doesn't take the line away while the enter waits.
        zone.feed(&[queue(Slot::Empty)]);
        assert_eq!(zone.model.refusal(), Some(ALREADY_QUEUED));
        zone.model.replied(1, Ok(()));
        assert_eq!(zone.model.release(), Some(Submit::Send("two".into())), "as it was at its enter");
        assert_eq!(zone.model.refusal(), None);
    }

    /// The markers and the plain attachments are those of the enter, none
    /// of them the first prompt's or attached since.
    #[test]
    fn its_attachments_are_those_of_the_enter() {
        let mut zone = Zone::ready();
        zone.model.attach(Draft::link("one.rs")).unwrap();
        zone.model.submit("one", false);
        assert_eq!(sends(&mut zone, "one", 1).len(), 1);
        zone.model.attach(Draft::link("two.rs")).unwrap();
        let marker = zone.model.attach_paste("pasted\n", 1, &[]).unwrap().marker;
        assert_eq!(zone.model.submit_marked(&format!("see {TOKEN_CHAR}!"), &[marker.0], false), Submit::Behind);
        zone.model.attach(Draft::link("three.rs")).unwrap();
        let later = zone.model.attach_paste("later\n", 1, &[]).unwrap().marker;

        zone.model.replied(1, Ok(()));
        assert_eq!(zone.model.release(), Some(Submit::Send("see !".into())));
        let SendStep::Upload(upload) = zone.model.start_send("see !") else { panic!("the paste goes first") };
        assert_eq!(upload.bytes.0.as_ref(), b"pasted\n");
        zone.model.uploading(2);
        let Replied::Send(SendStep::Prompt { attachments, .. }) = zone.model.replied(2, Ok(())) else { panic!("the prompt") };
        assert_eq!(
            attachments,
            [
                PromptAttachment::Link { path: "two.rs".into(), name: "two.rs".into(), at: None },
                PromptAttachment::Upload { upload: 2, at: Some(4) },
            ]
        );
        zone.model.sent(3, zone.model.sent_prompt("see !", false));
        zone.model.replied(3, Ok(()));
        let left: Vec<_> = zone.model.attachments().iter().map(|left| (left.draft.name().to_string(), left.draft.marker())).collect();
        assert_eq!(left, [("three.rs".into(), None), ("pasted text 2".into(), Some(later))]);
    }

    /// Two prompts' uploads go one after the other, and the second enter
    /// waits through the first's.
    #[test]
    fn the_second_prompts_uploads_start_after_the_first_is_taken() {
        let mut zone = Zone::ready();
        zone.model.attach(Draft::text("a", "first")).unwrap();
        zone.model.submit("one", false);
        assert!(matches!(zone.model.start_send("one"), SendStep::Upload(_)));
        zone.model.uploading(1);
        zone.model.attach(Draft::image("b.png", b"\x89PNG\r\n\x1a\npixels".to_vec()).unwrap()).unwrap();
        then_two(&mut zone);
        assert!(matches!(zone.model.replied(1, Ok(())), Replied::Send(SendStep::Prompt { .. })));
        zone.model.sent(2, zone.model.sent_prompt("one", false));
        assert_eq!(zone.model.release(), None, "uploaded, not taken");
        zone.model.replied(2, Ok(()));
        assert_eq!(zone.model.release(), Some(Submit::Send("two".into())));
        let SendStep::Upload(upload) = zone.model.start_send("two") else { panic!("an upload") };
        assert_eq!((upload.name.as_str(), upload.kind), ("b.png", UploadKind::Png));
    }

    /// The first prompt's own marker, in the rest because its text was
    /// edited, goes with the first prompt: alone, it is nothing to send.
    #[test]
    fn a_marker_of_the_prompt_ahead_isnt_sent_again() {
        let ahead = || {
            let mut zone = Zone::ready();
            let marker = zone.model.attach_paste("pasted\n", 1, &[]).unwrap().marker;
            zone.model.submit_marked(&format!("a{TOKEN_CHAR}"), &[marker.0], false);
            assert!(matches!(zone.model.start_send("a"), SendStep::Upload(_)));
            zone.model.uploading(1);
            (zone, marker.0)
        };
        let (mut zone, marker) = ahead();
        assert_eq!(zone.model.submit_marked(&TOKEN_CHAR.to_string(), &[marker], false), Submit::Nothing(Why::Blank));
        assert_eq!(zone.model.submit_marked(&format!("b{TOKEN_CHAR}"), &[marker], false), Submit::Behind);
        zone.model.replied(1, Ok(()));
        zone.model.sent(2, zone.model.sent_prompt("a", false));
        zone.model.replied(2, Ok(()));
        assert_eq!(zone.model.release(), Some(Submit::Send("b".into())));
        assert_eq!(sends(&mut zone, "b", 3), []);
    }

    /// A Brindle command behind the first prompt's text waits as a prompt
    /// does and is judged then; alone in the input it is judged at once.
    #[test]
    fn a_command_behind_a_prompt_runs_once_that_one_is_taken() {
        let mut zone = sent_one();
        assert_eq!(zone.model.submit("/exit", false), Submit::Zone(ZoneRun::Exit), "alone");
        assert_eq!(zone.model.submit("/exit now", false), Submit::Nothing(Why::TakesNothing), "alone");
        assert!(!zone.model.enter_behind());
        assert_eq!(zone.model.submit_rest("/exit", &[], false), Submit::Behind);
        zone.model.replied(1, Ok(()));
        assert_eq!(zone.model.release(), Some(Submit::Zone(ZoneRun::Exit)));

        let mut zone = sent_one();
        assert_eq!(zone.model.submit_rest("/exit now", &[], false), Submit::Behind);
        zone.model.replied(1, Ok(()));
        assert_eq!(zone.model.release(), Some(Submit::Nothing(Why::TakesNothing)));
        assert!(zone.model.refusal().is_some());

        let mut zone = sent_one();
        zone.model.submit_rest("/exit", &[], false);
        zone.model.replied(1, Err("no".into()));
        assert_eq!(zone.model.release(), None, "it stays in the input");
    }

    /// A prompt that waits, uploads included, is asked about before a close
    /// or a clear, until its answer; the status the zone shows, which its
    /// dots and notices follow, doesn't change for it.
    #[test]
    fn a_prompt_on_its_way_is_asked_about_and_shows_no_status() {
        let mut zone = Zone::ready();
        assert_eq!(zone.model.close_busy(), None);
        let shown = zone.model.shown_status();
        zone.model.attach(Draft::text("a", "first")).unwrap();
        zone.model.submit("one", false);
        zone.model.start_send("one");
        zone.model.uploading(1);
        assert_eq!(zone.model.close_busy(), Some(AgentBusy::Working), "uploading");
        zone.model.replied(1, Ok(()));
        zone.model.sent(2, zone.model.sent_prompt("one", false));
        assert_eq!(zone.model.close_busy(), Some(AgentBusy::Working), "submitted");
        assert_eq!(zone.model.shown_status(), shown);
        zone.model.replied(2, Ok(()));
        assert_eq!(zone.model.close_busy(), None, "answered");

        // One whose answer was lost waits for the replay.
        let mut zone = sent_one();
        zone.model.set_link(Link::Reconnecting);
        zone.model.replied(1, Err(ReplyError::Unanswered("gone".into())));
        assert_eq!(zone.model.close_busy(), Some(AgentBusy::Working));

        // Never for an agent that is gone or needs a login.
        type End = fn(&mut Zone);
        let ends: [End; 4] = [
            |zone| drop(zone.feed(&[login_required()])),
            |zone| drop(zone.feed(&[agent_state(AgentState::Exited { code: Some(1), stderr: String::new() })])),
            |zone| drop(zone.model.ended()),
            |zone| drop(zone.model.lost("gone")),
        ];
        for end in ends {
            let mut zone = sent_one();
            end(&mut zone);
            assert_eq!(zone.model.close_busy(), None);
        }
    }

    /// The other prompts that can be ahead: a launch's, a predicted one, and
    /// a Retry. None is in the input, so the enter is for all of it.
    #[test]
    fn a_prompt_that_wasnt_typed_is_waited_for_too() {
        let ahead: [fn(&Zone) -> Sent; 3] =
            [|zone| zone.model.sent_prompt("one", true), |zone| zone.model.suggested_prompt("one"), |_| Sent::Retry];
        for sent in ahead {
            let mut zone = Zone::ready();
            let sent = sent(&zone);
            zone.model.sent(1, sent.clone());
            assert!(!zone.model.typed_ahead(), "{sent:?}");
            then_two(&mut zone);
            zone.model.replied(1, Ok(()));
            assert_eq!(zone.model.release(), Some(Submit::Send("two".into())), "{sent:?}");

            let mut zone = Zone::ready();
            zone.model.sent(1, sent.clone());
            then_two(&mut zone);
            zone.model.replied(1, Err("no".into()));
            assert_eq!((zone.model.release(), zone.model.refusal()), (None, Some("no")), "{sent:?}");
        }
        // Both a typed prompt and a Retry: it waits for both, and goes only
        // when neither was refused.
        for (retried, goes) in [(Ok(()), Some(Submit::Send("two".into()))), (Err("no".into()), None)] {
            let mut zone = sent_one();
            zone.model.sent(2, Sent::Retry);
            then_two(&mut zone);
            zone.model.replied(1, Ok(()));
            assert_eq!(zone.model.release(), None);
            zone.model.replied(2, retried);
            assert_eq!(zone.model.release(), goes);
        }
    }

    /// Decision 5's table: each end forgets the enter, and a prompt taken
    /// later doesn't send it.
    #[test]
    fn everything_but_an_acceptance_forgets_it() {
        type End = fn(&mut Zone);
        let ends: [(&str, End); 11] = [
            ("refused", |zone| drop(zone.model.replied(1, Err("no".into())))),
            ("unanswered", |zone| drop(zone.model.replied(1, Err(ReplyError::Unanswered("gone".into()))))),
            ("the link down", |zone| drop(zone.model.set_link(Link::Reconnecting))),
            ("escape", |zone| assert!(zone.model.forget_enter())),
            ("edited", |zone| assert!(zone.model.entered_text(false))),
            ("a login", |zone| drop(zone.feed(&[login_required()]))),
            ("an exit", |zone| drop(zone.feed(&[agent_state(AgentState::Exited { code: Some(1), stderr: String::new() })]))),
            ("the session's end", |zone| drop(zone.model.ended())),
            ("a lost session", |zone| drop(zone.model.lost("gone"))),
            ("a broken one", |zone| drop(zone.model.broken("bad event"))),
            ("a new session", |zone| drop(zone.model.respawning())),
        ];
        for (what, end) in ends {
            let mut zone = sent_one();
            then_two(&mut zone);
            end(&mut zone);
            assert!(!zone.model.enter_behind(), "{what}");
            assert_eq!(zone.model.release(), None, "{what}");
            zone.model.replied(1, Ok(()));
            assert_eq!(zone.model.release(), None, "{what}: never later");
        }
        // Typing around it keeps it, and so does a submit while composing.
        let mut zone = sent_one();
        then_two(&mut zone);
        assert!(!zone.model.entered_text(true));
        assert_eq!(zone.model.submit("two k", true), Submit::Nothing(Why::Composing));
        assert!(zone.model.enter_behind());
    }

    /// Removing one of its attachments takes it back, a marker's included,
    /// during the first prompt's uploads too; that one's stay as they are,
    /// and one attached since can go.
    #[test]
    fn an_attachment_of_its_own_removed_forgets_it() {
        let entered = |ahead: Draft| {
            let mut zone = Zone::ready();
            zone.model.attach(ahead).unwrap();
            zone.model.submit("one", false);
            match zone.model.start_send("one") {
                SendStep::Upload(_) => zone.model.uploading(1),
                SendStep::Prompt { .. } => zone.model.sent(1, zone.model.sent_prompt("one", false)),
            }
            zone.model.attach(Draft::link("two.rs")).unwrap();
            let marker = zone.model.attach_paste("pasted\n", 1, &[]).unwrap().marker;
            assert_eq!(zone.model.submit_rest(&format!("two{TOKEN_CHAR}"), &[marker.0], false), Submit::Behind);
            zone.model.attach(Draft::link("late.rs")).unwrap();
            let keys: Vec<_> = zone.model.attachments().iter().map(|attached| attached.key).collect();
            (zone, keys, marker)
        };
        for ahead in [Draft::text("first", "a"), Draft::link("first.rs")] {
            let uploading = ahead.name() == "first";
            let (mut zone, keys, _) = entered(ahead.clone());
            zone.model.remove_attachment(keys[0]);
            assert_eq!(zone.model.attachments().len(), if uploading { 4 } else { 3 }, "what uploads stays");
            assert!(zone.model.backspace_at_start(true, false), "the late one");
            assert!(zone.model.enter_behind(), "neither was entered with it");
            zone.model.remove_attachment(keys[1]);
            assert!(!zone.model.enter_behind(), "uploading: {uploading}");

            let (mut zone, _, marker) = entered(ahead.clone());
            zone.model.tokens_removed(&[marker.0]);
            assert!(!zone.model.enter_behind(), "uploading: {uploading}");

            let (mut zone, _, _) = entered(ahead);
            zone.model.clear_attachments();
            assert!(!zone.model.enter_behind(), "uploading: {uploading}");
            assert_eq!(zone.model.attachments().len(), usize::from(uploading));
        }
    }

    /// The first prompt's uploads refused, stopped, or not sent.
    #[test]
    fn an_upload_that_ends_forgets_it() {
        let ends: [fn(&mut Zone); 4] = [
            |zone| drop(zone.model.replied(1, Err("too big".into()))),
            |zone| assert_eq!(zone.model.stop_send(), Some(1)),
            |zone| drop(zone.model.not_sent(Sent::Upload, NotSent::Gone)),
            |zone| drop(zone.model.not_sent(Sent::Upload, NotSent::Starting)),
        ];
        for end in ends {
            let mut zone = Zone::ready();
            zone.model.attach(Draft::text("a", "first")).unwrap();
            zone.model.submit("one", false);
            zone.model.start_send("one");
            zone.model.uploading(1);
            then_two(&mut zone);
            end(&mut zone);
            assert!(!zone.model.enter_behind());
            assert_eq!(zone.model.release(), None);
            assert_eq!(zone.model.drafts().len(), 1, "the attachment stays");
        }
    }

    /// Held again for a login, or by an older core: the first goes once
    /// after it, with its own paste, and the second stays with the reason.
    #[test]
    fn a_prompt_held_again_keeps_its_place_and_its_paste() {
        for why in ["session 3: the agent needs a login", "session 3: the agent isn't ready"] {
            let mut zone = Zone::starting(None);
            let marker = zone.model.attach_paste("pasted\n", 1, &[]).unwrap().marker;
            assert_eq!(zone.model.submit_marked(&format!("one{TOKEN_CHAR}"), &[marker.0], false), Submit::Held);
            assert_eq!(zone.model.submit("two", false), Submit::Nothing(Why::AlreadyQueued), "held, not on its way");
            zone.model.session_running();
            zone.feed(&[agent_state(AgentState::starting())]);
            assert!(matches!(zone.model.start_send("one"), SendStep::Upload(_)));
            zone.model.uploading(1);
            assert!(zone.model.typed_ahead());
            then_two(&mut zone);
            zone.model.replied(1, Ok(()));
            zone.model.sent(2, zone.model.sent_prompt("one", false));
            assert_eq!(zone.model.replied(2, Err(failed(why))), Replied::Nothing);
            assert_eq!((zone.model.release(), zone.model.refusal()), (None, Some(ALREADY_QUEUED)), "{why}");
            assert_eq!(zone.feed(&[ready()]).first, Some(First::SendTyped("one".into())), "{why}");
            assert!(matches!(zone.model.start_send("one"), SendStep::Upload(_)), "{why}: with its paste");
        }
        // A launch's prompt.
        let mut zone = Zone::new(Some("one"));
        zone.feed(&[agent_state(AgentState::starting())]);
        zone.model.sent(1, zone.model.sent_prompt("one", true));
        then_two(&mut zone);
        zone.model.replied(1, Err(failed("session 3: the agent needs a login")));
        assert_eq!((zone.model.release(), zone.model.refusal()), (None, Some(ALREADY_QUEUED)));
        assert_eq!(zone.feed(&[ready()]).first, Some(First::Send("one".into())));
    }

    /// The link drops: the enter is gone whatever the replay says. One
    /// pressed after it, before the replay settles the first, waits for that.
    #[test]
    fn a_dropped_link_and_the_replay_that_settles_the_first() {
        for later in [false, true] {
            for taken in [true, false] {
                let mut zone = sent_one();
                then_two(&mut zone);
                zone.model.set_link(Link::Reconnecting);
                zone.model.replied(1, Err(ReplyError::Unanswered("gone".into())));
                assert_eq!(zone.model.submit("two", false), Submit::Nothing(Why::NotReady(DisabledWhy::Reconnecting)));
                zone.model.set_link(Link::Up);
                if later {
                    assert!(zone.model.typed_ahead());
                    then_two(&mut zone);
                }
                let entries = if taken { vec![ready(), added(1, user("one"))] } else { vec![ready()] };
                let replied = zone.replay(&entries).replied;
                assert_eq!(replied, Some(if taken { Replied::Taken } else { Replied::Nothing }));
                let goes = (later && taken).then(|| Submit::Send("two".into()));
                assert_eq!(zone.model.release(), goes, "later: {later}, taken: {taken}");
            }
        }
    }

    /// Entered right after a stop: it goes to the server, which holds it in
    /// the queue until the turn has stopped.
    #[test]
    fn a_message_right_after_a_stop_is_queued_as_before() {
        let mut zone = sent_one();
        zone.feed(&[turn(TurnState::Cancelling)]);
        then_two(&mut zone);
        zone.model.replied(1, Ok(()));
        assert_eq!(zone.model.release(), Some(Submit::Send("two".into())));
    }
}
