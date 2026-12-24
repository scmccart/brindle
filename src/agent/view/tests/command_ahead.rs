//! A Brindle command alone in the input while a prompt waits for its answer
//! (OpenSpec change `agents-enter-while-sending`, decision 4): it runs at
//! once, on every path to an enter. Behind that prompt's text it waits, as
//! any text does.

use super::*;
use crate::agent::AgentAsk;
use crate::agent::model::Draft;
use brindle_remote_protocol::client::OptionValue;

/// A prompt that waits and isn't in the input when the command is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Waits {
    Launch,
    LaunchWhileStarting,
    /// A typed one, whose text the command replaced.
    Replaced,
    ReplacedWhileUploading,
    Retry,
}

const AHEAD: [Waits; 5] =
    [Waits::Launch, Waits::LaunchWhileStarting, Waits::Replaced, Waits::ReplacedWhileUploading, Waits::Retry];

/// The ways an enter comes: from the command's list, with that closed, past
/// it, and as the action.
#[derive(Debug, Clone, Copy)]
enum Path {
    List,
    Enter,
    CtrlEnter,
    Action,
}

const PATHS: [Path; 4] = [Path::List, Path::Enter, Path::CtrlEnter, Path::Action];

fn waiting_on(ahead: Waits) -> Fixture {
    let mut app = app();
    let first = match ahead {
        Waits::Launch | Waits::LaunchWhileStarting => Some("launch it"),
        Waits::Replaced | Waits::ReplacedWhileUploading | Waits::Retry => None,
    };
    let zone = Zone::new(first, &mut app);
    zone.clears.set(true);
    let mut f = Fixture::over(zone, app);
    let state = if ahead == Waits::LaunchWhileStarting { Event::Agent { state: AgentState::starting() } } else { ready() };
    f.feed(&[state, model_options()]);
    if ahead == Waits::ReplacedWhileUploading {
        f.zone.agent.update(f.cx, |agent, cx| assert!(agent.attach_draft(Draft::text("a", "b"), "it", cx)));
    }
    match ahead {
        Waits::Launch | Waits::LaunchWhileStarting => {}
        Waits::Replaced | Waits::ReplacedWhileUploading => {
            f.cx.simulate_input("one");
            f.cx.simulate_keystrokes("enter ctrl-a");
        }
        Waits::Retry => f.zone.agent.update(f.cx, |agent, cx| agent.retry(crate::agent::transcript::EntryId(1), cx)),
    }
    f.settle();
    assert_eq!(f.calls().len(), 1, "{ahead:?}: a prompt waits");
    f
}

/// Presses enter by `path`.
fn enter(f: &mut Fixture, path: Path) {
    let listed = f.zone.agent.read_with(f.cx, |agent, _| agent.model().completion().is_some());
    match path {
        Path::Enter if listed => f.cx.simulate_keystrokes("escape enter"),
        Path::List | Path::Enter => f.cx.simulate_keystrokes("enter"),
        Path::CtrlEnter => f.cx.simulate_keystrokes("ctrl-enter"),
        Path::Action => f.cx.dispatch_action(crate::actions::AgentSubmit),
    }
    f.settle();
}

/// What a command alone in the input did.
#[derive(Debug, PartialEq)]
struct Did {
    asks: Vec<AgentAsk>,
    calls: Vec<Call>,
    draft: String,
}

fn did(ahead: Waits, command: &str, path: Path) -> Did {
    let mut f = waiting_on(ahead);
    let mut asks = f.cx.events::<AgentAsk, _>(&f.zone.agent);
    f.cx.simulate_input(command);
    enter(&mut f, path);
    assert!(!f.zone.agent.read_with(f.cx, |agent, _| agent.model().enter_behind()), "{ahead:?} {path:?}: not remembered");
    Did { asks: std::iter::from_fn(|| asks.try_recv().ok()).collect(), calls: f.calls(), draft: f.draft() }
}

/// As before the change wherever an enter reached the zone. Enter and
/// ctrl-enter on a submitted input didn't, and do now.
#[test]
fn a_command_alone_runs_at_once_on_every_path() {
    let sonnet = || Call::SetOption("model".into(), OptionValue::Choice { value: "sonnet".into() });
    for ahead in AHEAD {
        for path in PATHS {
            let ran = |asks: Vec<AgentAsk>, calls: Vec<Call>| Did { asks, calls, draft: String::new() };
            assert_eq!(did(ahead, "/exit", path), ran(vec![AgentAsk::Close], vec![]), "{ahead:?} {path:?}");
            assert_eq!(did(ahead, "/model sonnet", path), ran(vec![], vec![sonnet()]), "{ahead:?} {path:?}");
            // A starting agent is busy: the window asks first.
            let clear = match ahead {
                Waits::LaunchWhileStarting => ran(vec![AgentAsk::ConfirmClear], vec![]),
                Waits::Launch | Waits::Replaced | Waits::ReplacedWhileUploading | Waits::Retry => ran(vec![], vec![Call::Clear(None)]),
            };
            assert_eq!(did(ahead, "/clear", path), clear, "{ahead:?} {path:?}");
            for refused in ["/exit now", "/model nope"] {
                let kept = Did { asks: vec![], calls: vec![], draft: refused.into() };
                assert_eq!(did(ahead, refused, path), kept, "{ahead:?} {path:?}");
            }
        }
    }
}

/// Behind the first prompt's text the input isn't a command: it waits, and
/// runs as one when its turn comes.
#[test]
fn a_command_behind_the_prompts_text_waits_on_every_path() {
    for path in PATHS {
        let mut f = Fixture::new();
        f.feed(&[ready()]);
        let mut asks = f.cx.events::<AgentAsk, _>(&f.zone.agent);
        f.cx.simulate_input("one");
        f.cx.simulate_keystrokes("enter");
        f.cx.simulate_input("/exit");
        enter(&mut f, path);
        assert_eq!((asks.try_recv().ok(), f.draft().as_str()), (None, "one/exit"), "{path:?}");
        f.zone.sink.reply(1, Ok(()));
        f.settle();
        assert_eq!((asks.try_recv().ok(), f.draft().as_str()), (Some(AgentAsk::Close), ""), "{path:?}");
        assert_eq!(f.calls(), [Call::Prompt("one".into())], "{path:?}");
    }
}
