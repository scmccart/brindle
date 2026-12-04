//! How [`ChannelEvent`]s cross [`EventGate`]: classifying terminal events
//! into [`Kind`]s and putting merged values in the gate's slots.

use alacritty_terminal::event::Event as AlacEvent;

use super::ChannelEvent;
use crate::notify::osc::Found;
pub use crate::zone_feed::events::{Admit, EventGate, Kind, Merge, Recovered};

/// What `event` is to the gate (design, decision 2's table). It names every
/// variant of [`ChannelEvent`], [`Found`] and alacritty's event, so a new
/// one can't pass unclassified.
pub fn kind_of(event: &ChannelEvent) -> Kind {
    const SIDE: Kind = Kind::Side { status: false };
    match event {
        ChannelEvent::Alac(event) => match event {
            AlacEvent::Wakeup => Kind::Merged(Merge::Wakeup),
            AlacEvent::Title(_) | AlacEvent::ResetTitle => Kind::Merged(Merge::Title),
            AlacEvent::ClipboardStore(ty, _) => Kind::Merged(Merge::Clipboard(*ty)),
            AlacEvent::Exit | AlacEvent::ChildExit(_) => Kind::Life,
            AlacEvent::Bell
            | AlacEvent::PtyWrite(_)
            | AlacEvent::ColorRequest(..)
            | AlacEvent::TextAreaSizeRequest(_)
            | AlacEvent::ClipboardLoad(..) => SIDE,
            AlacEvent::MouseCursorDirty | AlacEvent::CursorBlinkingChange => Kind::Ignored,
        },
        ChannelEvent::Osc(found) => match found {
            // A dropped OSC 99 chunk loses that part of its notification
            // only.
            Found::Notice(_) | Found::Kitty(_) => SIDE,
            // A dropped progress report or context message leaves the
            // progress or the contexts stale, as a dropped status report
            // leaves the records: all three start over.
            Found::Status(_)
            | Found::Progress(_)
            | Found::Context(_)
            | Found::PromptStart
            | Found::Reset => Kind::Side { status: true },
            // Never sent as itself: the reader tags it with its screen
            // ([`ChannelEvent::Pointer`]).
            Found::Pointer(_) => Kind::Ignored,
        },
        // A dropped pointer op leaves the stacks stale, so they start over
        // with the records.
        ChannelEvent::Pointer(..) => Kind::Side { status: true },
        ChannelEvent::Merged(merge) => Kind::Merged(*merge),
        ChannelEvent::Foreground => Kind::Merged(Merge::Foreground),
        ChannelEvent::Replay(_)
        | ChannelEvent::Lost
        | ChannelEvent::Failed
        | ChannelEvent::Broken(_)
        | ChannelEvent::InputRefused
        | ChannelEvent::Exited(_) => Kind::Life,
    }
}

/// What to queue for `event`, if anything: a merged event's value goes in
/// `gate`'s slot and its marker ([`ChannelEvent::Merged`]) is queued only
/// when none waits; the others are queued, dropped or ignored as
/// [`EventGate::admit`] says.
pub fn pass(gate: &mut EventGate, event: ChannelEvent) -> Option<ChannelEvent> {
    let kind = kind_of(&event);
    let queued = match kind {
        Kind::Merged(merge) => {
            put(gate, event);
            ChannelEvent::Merged(merge)
        }
        Kind::Life | Kind::Side { .. } | Kind::Ignored => event,
    };
    match gate.admit(kind) {
        Admit::Queue => Some(queued),
        Admit::Merged | Admit::Dropped | Admit::Ignored => None,
    }
}

/// Puts a merged event's value in its slot. A wakeup, a foreground report
/// and a marker carry none.
fn put(gate: &mut EventGate, event: ChannelEvent) {
    match event {
        ChannelEvent::Alac(AlacEvent::Title(title)) => gate.put_title(Some(title)),
        ChannelEvent::Alac(AlacEvent::ResetTitle) => gate.put_title(None),
        ChannelEvent::Alac(AlacEvent::ClipboardStore(ty, text)) => gate.put_clipboard(ty, text),
        ChannelEvent::Alac(_)
        | ChannelEvent::Osc(_)
        | ChannelEvent::Pointer(..)
        | ChannelEvent::Merged(_)
        | ChannelEvent::Foreground
        | ChannelEvent::Replay(_)
        | ChannelEvent::Lost
        | ChannelEvent::Failed
        | ChannelEvent::Broken(_)
        | ChannelEvent::InputRefused
        | ChannelEvent::Exited(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::term::ClipboardType;

    use super::*;

    const SIDE: Kind = Kind::Side { status: false };
    const STATUS: Kind = Kind::Side { status: true };

    #[test]
    fn every_event_has_the_kind_the_design_gives_it() {
        use std::sync::Arc;

        use crate::notify::osc::{Notice, Source};
        use crate::terminal::status::Message;

        let clipboard = ClipboardType::Clipboard;
        let selection = ClipboardType::Selection;
        let alac = |event: AlacEvent| kind_of(&ChannelEvent::Alac(event));
        let found = |found: Found| kind_of(&ChannelEvent::Osc(found));

        assert_eq!(alac(AlacEvent::Wakeup), Kind::Merged(Merge::Wakeup));
        assert_eq!(
            alac(AlacEvent::Title("t".into())),
            Kind::Merged(Merge::Title)
        );
        assert_eq!(alac(AlacEvent::ResetTitle), Kind::Merged(Merge::Title));
        assert_eq!(
            alac(AlacEvent::ClipboardStore(clipboard, "c".into())),
            Kind::Merged(Merge::Clipboard(clipboard))
        );
        assert_eq!(
            alac(AlacEvent::ClipboardStore(selection, "s".into())),
            Kind::Merged(Merge::Clipboard(selection))
        );
        assert_eq!(
            kind_of(&ChannelEvent::Foreground),
            Kind::Merged(Merge::Foreground)
        );
        for merge in [
            Merge::Wakeup,
            Merge::Title,
            Merge::Foreground,
            Merge::Clipboard(selection),
        ] {
            assert_eq!(
                kind_of(&ChannelEvent::Merged(merge)),
                Kind::Merged(merge),
                "a marker is its kind"
            );
        }

        for life in [
            ChannelEvent::Replay(true),
            ChannelEvent::Replay(false),
            ChannelEvent::Lost,
            ChannelEvent::Failed,
            ChannelEvent::Broken("why".into()),
            ChannelEvent::InputRefused,
            ChannelEvent::Exited(Some(1)),
            ChannelEvent::Alac(AlacEvent::Exit),
            ChannelEvent::Alac(AlacEvent::ChildExit(std::process::ExitStatus::default())),
        ] {
            assert_eq!(kind_of(&life), Kind::Life, "{}", described(&life));
        }

        for side in [
            AlacEvent::Bell,
            AlacEvent::PtyWrite("reply".into()),
            AlacEvent::ColorRequest(0, Arc::new(|_| String::new())),
            AlacEvent::TextAreaSizeRequest(Arc::new(|_| String::new())),
            AlacEvent::ClipboardLoad(clipboard, Arc::new(|_| String::new())),
        ] {
            assert_eq!(alac(side.clone()), SIDE, "{side:?}");
        }
        let notice = Notice {
            source: Source::Osc9,
            title: "t".into(),
            body: "b".into(),
        };
        assert_eq!(found(Found::Notice(notice)), SIDE);
        let chunk = brindle_term_core::kitty::parse(b"i=a:d=0;part").unwrap();
        assert_eq!(
            found(Found::Kitty(chunk)),
            SIDE,
            "a dropped chunk resets nothing"
        );
        for status in [
            Found::Status(Message::Query),
            Found::Status(Message::Clear { id: None }),
            Found::Progress(brindle_term_core::progress::Report::Clear),
            Found::Context(brindle_term_core::context::parse(b"end=a").unwrap()),
            Found::PromptStart,
            Found::Reset,
        ] {
            assert_eq!(found(status), STATUS);
        }
        let op = || crate::terminal::pointer::Op::Pop;
        assert_eq!(
            kind_of(&ChannelEvent::Pointer(
                crate::terminal::pointer::Screen::Primary,
                op()
            )),
            STATUS
        );
        assert_eq!(
            found(Found::Pointer(op())),
            Kind::Ignored,
            "only the tagged op is queued"
        );

        assert_eq!(alac(AlacEvent::MouseCursorDirty), Kind::Ignored);
        assert_eq!(alac(AlacEvent::CursorBlinkingChange), Kind::Ignored);
    }

    fn described(event: &ChannelEvent) -> String {
        match event {
            ChannelEvent::Alac(event) => format!("{event:?}"),
            ChannelEvent::Replay(active) => format!("Replay({active})"),
            ChannelEvent::Broken(why) => format!("Broken({why})"),
            ChannelEvent::Lost => "Lost".into(),
            ChannelEvent::Failed => "Failed".into(),
            ChannelEvent::InputRefused => "InputRefused".into(),
            ChannelEvent::Exited(code) => format!("Exited({code:?})"),
            ChannelEvent::Osc(_)
            | ChannelEvent::Pointer(..)
            | ChannelEvent::Merged(_)
            | ChannelEvent::Foreground => "other".into(),
        }
    }

    #[test]
    fn a_merged_event_queues_its_marker_once_and_its_slot_keeps_the_latest_value() {
        let mut gate = EventGate::default();
        let title = |title: &str| ChannelEvent::Alac(AlacEvent::Title(title.into()));
        assert!(matches!(
            pass(&mut gate, title("one")),
            Some(ChannelEvent::Merged(Merge::Title))
        ));
        assert!(pass(&mut gate, title("two")).is_none(), "its marker waits");
        assert!(pass(&mut gate, ChannelEvent::Alac(AlacEvent::Wakeup)).is_some());
        assert!(pass(&mut gate, ChannelEvent::Alac(AlacEvent::Wakeup)).is_none());
        assert!(pass(&mut gate, ChannelEvent::Alac(AlacEvent::MouseCursorDirty)).is_none());
        assert!(matches!(
            pass(&mut gate, ChannelEvent::Lost),
            Some(ChannelEvent::Lost)
        ));

        assert_eq!(
            gate.took([
                Kind::Merged(Merge::Title),
                Kind::Merged(Merge::Wakeup),
                Kind::Life
            ]),
            None
        );
        assert_eq!(gate.take_title(), Some(Some("two".into())));
        assert!(matches!(
            pass(&mut gate, ChannelEvent::Alac(AlacEvent::ResetTitle)),
            Some(ChannelEvent::Merged(Merge::Title))
        ));
        assert_eq!(gate.take_title(), Some(None));
    }
}
