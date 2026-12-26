//! The `Remote` button after the session's options (OpenSpec change
//! `agents-remote-control`, tasks 5.1 and 5.2): what it shows in each state,
//! its menu, and what the menu's rows do.

use brindle_ui::{DropdownMenu, FooterItem, FooterMark};

use super::*;
use crate::agent::transcript::{RemoteControl, RemoteLink, SlashCommand};
use crate::agent::view::REMOTE_ITEM;

const LINK: &str = "https://claude.ai/code/session_1";

/// A menu row's label, and what it says while disabled.
type Row = (String, Option<String>);

/// The agent's commands, `/remote-control` with `hint` among them.
fn offers(hint: &str) -> Event {
    let command = |name: &str, hint: Option<&str>| SlashCommand {
        name: name.into(),
        description: "d".into(),
        hint: hint.map(str::to_string),
        skill: None,
        sets: None,
        prefix: false,
    };
    Event::commands(vec![command("compact", None), command("remote-control", Some(hint))])
}

fn state(state: Option<RemoteControl>) -> Event {
    Event::RemoteControl { state }
}

fn on(link: Option<&str>) -> Event {
    state(Some(RemoteControl::On { link: link.map(|link| RemoteLink::parse(link).expect("a link")) }))
}

impl Fixture {
    /// A ready zone with one option, whose agent offers Remote Control.
    fn with_remote() -> Self {
        let mut f = Self::new();
        f.feed(&[ready(), model_options(), offers("[session name | off]")]);
        f
    }

    /// The prompt input's last footer item, when it is the button.
    fn remote_item(&mut self) -> Option<(FooterMark, String)> {
        let footer = self.view.read_with(self.cx, |view, cx| view.prompt.read(cx).footer().to_vec());
        match footer.last() {
            Some(FooterItem::Status { key, label, name, mark, .. }) => {
                assert_eq!((key.as_ref(), label.as_ref()), (REMOTE_ITEM, "Remote"));
                Some((*mark, name.to_string()))
            }
            Some(FooterItem::Select { .. } | FooterItem::OnOff { .. }) | None => None,
        }
    }

    fn remote_menu(&mut self) -> Option<Entity<DropdownMenu>> {
        self.view.read_with(self.cx, |view, cx| view.prompt.read(cx).footer_menu(REMOTE_ITEM).cloned())
    }

    /// Presses the button, giving its menu's heading and rows, each its
    /// label and what a disabled one says; `None` when nothing opened.
    fn open_remote(&mut self) -> Option<(String, Vec<Row>)> {
        let button = self.cx.debug_bounds("prompt-footer-1").expect("the button, after the option");
        self.cx.simulate_click(button.center(), Modifiers::none());
        self.settle();
        let menu = self.remote_menu()?;
        assert!(menu.read_with(self.cx, |menu, _| menu.is_open()));
        let entries = menu.read_with(self.cx, |menu, _| menu.entries().to_vec());
        let MenuEntry::Label(heading) = &entries[0] else { panic!("{entries:?}") };
        let rows = entries.iter().filter_map(MenuEntry::item).map(|item| {
            assert_eq!(item.disabled, item.description.is_some(), "a disabled row says why, and no other");
            (item.label.to_string(), item.description.as_ref().map(ToString::to_string))
        });
        Some((heading.to_string(), rows.collect()))
    }

    fn clipboard(&mut self) -> Option<String> {
        self.cx.read_from_clipboard().and_then(|item| item.text())
    }
}

fn rows(labels: &[&str]) -> Vec<Row> {
    labels.iter().map(|label| (label.to_string(), None)).collect()
}

/// Specs "Connected", "Not known", "Not offered", "On without a link", and
/// decision 7's table: the button's mark and its menu in each state, no
/// message about it, and none where the agent offers nothing.
#[test]
fn the_remote_button_shows_the_state_the_server_reports() {
    let mut f = Fixture::new();
    f.feed(&[ready(), model_options()]);
    assert_eq!(f.remote_item(), None, "no command");
    f.feed(&[offers("[device]")]);
    assert_eq!(f.remote_item(), None, "a person's own command");

    let mut f = Fixture::with_remote();
    assert_eq!(f.remote_item(), Some((FooterMark::Off, "Remote Control".to_string())), "not known, and not said to be off");
    assert!(f.cx.debug_bounds("button-dot").is_none() && f.cx.debug_bounds("button-label-muted").is_some());
    let entries = f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().blocks().len());
    assert_eq!(f.open_remote(), Some(("Remote Control".into(), rows(&["Turn On"]))));
    f.cx.simulate_keystrokes("escape");

    f.feed(&[on(Some(LINK))]);
    assert_eq!(f.remote_item(), Some((FooterMark::On, "Remote Control, connected".into())));
    assert!(f.cx.debug_bounds("button-dot").is_some() && f.cx.debug_bounds("button-label-muted").is_none());
    let connected = "Remote Control connected".to_string();
    let all = rows(&["Open Session Link", "Copy Session Link", "Turn Off"]);
    assert_eq!(f.open_remote(), Some((connected.clone(), all)));
    f.cx.simulate_keystrokes("escape");
    f.feed(&[on(None)]);
    assert_eq!(f.open_remote(), Some((connected, rows(&["Turn Off"]))));
    f.cx.simulate_keystrokes("escape");

    f.feed(&[state(Some(RemoteControl::Changing { on: false }))]);
    assert_eq!(f.remote_item(), Some((FooterMark::Busy, "Remote Control, changing".into())));
    assert_eq!(f.open_remote(), None, "a press opens nothing");
    f.feed(&[state(Some(RemoteControl::Off))]);
    assert_eq!(f.remote_item(), Some((FooterMark::Off, "Remote Control, not connected".into())));
    assert_eq!(f.view.read_with(f.cx, |view, cx| view.agent.read(cx).model().blocks().len()), entries, "no message");
    assert!(f.calls().is_empty());
}

/// Spec "Turned off": choosing Turn Off asks the server once and changes
/// nothing itself; the button follows what the server says.
#[test]
fn turning_it_off_asks_the_server_and_waits_for_its_word() {
    let mut f = Fixture::with_remote();
    f.feed(&[on(None)]);
    f.open_remote();
    f.cx.simulate_keystrokes("down enter");
    f.settle();
    assert_eq!(f.calls(), [Call::RemoteControl(false)]);
    assert_eq!(f.remote_item().map(|(mark, _)| mark), Some(FooterMark::On), "as the server last said");
    f.feed(&[state(Some(RemoteControl::Changing { on: false }))]);
    f.zone.sink.reply(1, Ok(()));
    f.settle();
    assert_eq!(f.remote_item().map(|(mark, _)| mark), Some(FooterMark::Busy));
    f.feed(&[state(Some(RemoteControl::Off))]);
    f.open_remote();
    f.cx.simulate_keystrokes("down enter");
    f.settle();
    assert_eq!(f.calls(), [Call::RemoteControl(true)]);
}

/// Until the server's word comes, a second press asks nothing more.
#[test]
fn a_second_press_asks_once() {
    let mut f = Fixture::with_remote();
    for _ in 0..2 {
        f.open_remote();
        f.cx.simulate_keystrokes("down enter");
        f.settle();
    }
    f.cx.dispatch_action(crate::actions::AgentRemoteControlOn);
    f.settle();
    assert_eq!(f.calls(), [Call::RemoteControl(true)]);
}

/// Decision 4: while Remote Control changes, escape and `agent_cancel` send
/// the stop, a second press another, and a held key one; the zone shows no
/// stop button, but where the agent's own turn runs, whose button sends it.
#[test]
fn a_stop_reaches_the_server_while_it_changes() {
    use crate::agent::transcript::AgentTurn;
    let changing = || state(Some(RemoteControl::Changing { on: true }));
    let mut f = Fixture::with_remote();
    f.key_down("escape", false);
    assert!(f.calls().is_empty(), "nothing to stop");
    f.key_up("escape");
    f.feed(&[changing()]);
    f.focus_prompt();
    for press in ["the first", "the second"] {
        f.key_down("escape", false);
        assert_eq!(f.calls(), [Call::Cancel], "{press}");
        for _ in 0..30 {
            f.cx.executor().advance_clock(Duration::from_millis(33));
            f.key_down("escape", false);
        }
        assert!(f.calls().is_empty(), "{press}, held");
        f.key_up("escape");
    }
    f.cx.dispatch_action(crate::actions::AgentCancel);
    f.settle();
    assert_eq!(f.calls(), [Call::Cancel]);
    f.feed(&[Event::AgentTurn { state: AgentTurn::Running }]);
    let button = f.cx.debug_bounds("prompt-submit").expect("the stop button");
    f.cx.simulate_click(button.center(), Modifiers::none());
    f.settle();
    assert_eq!(f.calls(), [Call::Cancel]);
    f.feed(&[Event::AgentTurn { state: AgentTurn::Idle }, state(None)]);
    f.cx.dispatch_action(crate::actions::AgentCancel);
    f.settle();
    assert!(f.calls().is_empty(), "over");
}

/// The menu open as the change begins closes, and the prompt has the focus
/// again.
#[test]
fn a_menu_open_when_it_changes_gives_the_focus_back() {
    let mut f = Fixture::with_remote();
    f.focus_prompt();
    f.feed(&[on(None)]);
    f.open_remote();
    f.feed(&[state(Some(RemoteControl::Changing { on: false }))]);
    f.cx.simulate_input("typed");
    assert_eq!(f.draft(), "typed");
}

/// Specs "Copy the link" and "While the agent works": the link copies also
/// during a turn, when Turn Off is disabled and says why.
#[test]
fn the_link_copies_also_while_the_agent_works() {
    let mut f = Fixture::with_remote();
    f.feed(&[on(Some(LINK)), added(1, user("go")), working()]);
    let working = Some("The agent is working".to_string());
    let (_, shown) = f.open_remote().expect("its menu");
    assert_eq!(shown[2], ("Turn Off".to_string(), working));
    f.cx.simulate_keystrokes("down down enter");
    f.settle();
    assert_eq!(f.clipboard().as_deref(), Some(LINK));
    assert!(f.calls().iter().all(|call| !matches!(call, Call::RemoteControl(_))));
}

/// Open Session Link hands the opener the link, and a failure's words don't
/// have it.
#[cfg(unix)]
#[test]
fn the_link_opens_with_the_settings_opener() {
    use gpui::BorrowAppContext as _;
    let dir = crate::test_support::TempDir::new("remote-control-opener");
    let (log, opener) = (dir.join("opened.txt"), dir.join("opener"));
    crate::test_support::write_executable(&opener, &format!("#!/bin/sh\nprintf '%s' \"$1\" > '{}'\nexit 3\n", log.display()));
    let mut f = Fixture::with_remote();
    let program = crate::settings::LinkOpener::Program(opener.display().to_string());
    f.cx.update(|_, cx| cx.update_global::<crate::settings::Settings, _>(|settings, _| settings.set_link_opener(program)));
    let said = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let agent = f.zone.agent.clone();
    let heard = said.clone();
    let _watch = f.cx.update(|_, cx| {
        cx.subscribe(&agent, move |_, refused: &crate::agent::OptionRefused, _| heard.borrow_mut().push(refused.0.clone()))
    });
    f.feed(&[on(Some(LINK))]);
    f.open_remote();
    f.cx.simulate_keystrokes("down enter");
    crate::test_support::wait::until("the opener's failure said", std::time::Duration::from_secs(10), || {
        f.settle();
        (!said.borrow().is_empty()).then_some(())
    });
    assert_eq!(std::fs::read_to_string(&log).expect("opened"), LINK);
    let program = opener.display();
    assert_eq!(*said.borrow(), [format!("couldn't open the session link: {program} exited with status 3")]);
}

/// Tab passes over the button, and a narrow zone wraps it onto a row of its
/// own, whole.
#[test]
fn the_remote_button_is_no_stop_and_wraps() {
    let mut f = Fixture::new();
    f.feed(&[ready(), model_options()]);
    f.focus_prompt();
    let stops = f.tabs(2);
    f.feed(&[offers("[session name | off]"), on(Some(LINK))]);
    f.focus_prompt();
    assert_eq!(f.tabs(2), stops, "no stop");
    f.cx.simulate_resize(gpui::size(px(640.), px(480.)));
    f.settle();
    let place = |f: &mut Fixture, name: &'static str| f.cx.debug_bounds(name).expect("drawn");
    let (option, remote) = (place(&mut f, "prompt-footer-0"), place(&mut f, "prompt-footer-1"));
    assert!(remote.left() >= option.right() && remote.top() == option.top(), "{option:?} {remote:?}");
    f.cx.simulate_resize(gpui::size(px(180.), px(480.)));
    f.settle();
    let (option, remote) = (place(&mut f, "prompt-footer-0"), place(&mut f, "prompt-footer-1"));
    assert!(remote.top() >= option.bottom(), "{option:?} {remote:?}");
    assert!(remote.left() >= px(0.) && remote.right() <= px(180.), "{remote:?}");
}
