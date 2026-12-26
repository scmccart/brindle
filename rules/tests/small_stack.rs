//! What a person may write in a rule never overflows the stack, which would
//! end the process that reads it. Windows gives a program's main thread 1 MiB,
//! the smallest there is, and an unoptimised build takes the most of it. An
//! overflow here ends the whole test program: that is the failure.

use std::thread;

use brindle_rules::{Answer, Decision, Failure, Filter, Mode, Steps, Why, lint};
use serde_json::{Value, json};

/// The deepest filters below take a little over half of it, measured on Linux.
const MAIN_THREAD: usize = 1024 * 1024;

fn on_a_small_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let thread = thread::Builder::new().stack_size(MAIN_THREAD).spawn(work).expect("a thread");
    thread.join().expect("no panic")
}

/// `piece` as often as 4 KiB holds it.
fn filled(piece: &str) -> String {
    piece.repeat(4096 / piece.len())
}

/// Every token by which jaq's lexer or its parser calls itself, and those
/// that make its tree deep.
#[test]
fn four_kib_of_any_opening_token_is_refused() {
    for piece in [
        "(", "[", "{", "|", ".|", "-", "- ", "\"\\(", "any(", "inside(", "f(", ".[", ".a[", "[(", "{a:", "{(", "{\"a\":", "$x[",
        "def ", "def f: ", "def f(g): ", "if ", "if . then ", "if . then . else ", ". as $x | ", ". as [", ". as {a:",
        "reduce ", "reduce . as $x (", "foreach ", "foreach . as $x (", "try ", "try . catch ", "label $x | ",
        "@json \"\\(", ".,", ".//", ".==", ".<", ". and ", ". or ", ".=", ".|=", ".+", ".+=", ".//=", ".*",
    ] {
        let text = filled(piece);
        let refused = on_a_small_stack(move || Filter::read(&text).is_err());
        assert!(refused, "4 KiB of `{piece}`");
    }
}

/// The brackets that are never closed say so by their number, before jaq's
/// lexer is called.
#[test]
fn brackets_are_counted_before_the_lexer() {
    for open in ["(", "[", "{"] {
        let text = filled(open);
        let refusal = on_a_small_stack(move || Filter::read(&text)).expect_err("a refusal");
        assert_eq!((refusal.place, refusal.why), (33, Why::TooNested), "{open}");
    }
}

/// The deepest filters there are: 32 levels of brackets or pipes, with 128
/// operators in the innermost. One more of either is refused.
#[test]
fn the_deepest_filters_are_read_run_and_dropped() {
    let list = |depth: usize| (0..depth).fold(json!(1), |inner, _| json!([inner]));
    let deepest = |open: &str, close: &str, joint: &str| {
        let operators = joint.repeat(128);
        format!("{}.{operators}{}", open.repeat(32), close.repeat(32))
    };
    for (filter, input) in [
        (deepest("(", ")", ",."), json!(1)),
        (deepest("(", ")", "//."), json!(null)),
        (deepest("(", ")", "==."), json!(1)),
        (deepest("(", ")", "<=1"), json!(1)),
        (deepest("inside(", ")", "//."), json!(null)),
        (deepest("any(", ")", ",."), list(32)),
        (deepest("all(", ")", "==."), list(32)),
        (deepest(".|", "", ",."), json!(1)),
        (deepest(". and ", "", "==."), json!(1)),
        (deepest("false or ", "", "//."), json!(1)),
        // An operator at each level, and the rest of them in the innermost.
        (format!("{}.{}{}", "(1==".repeat(32), "==.".repeat(96), ")".repeat(32)), json!(1)),
    ] {
        on_a_small_stack(move || {
            let read = Filter::read(&filter).unwrap_or_else(|refusal| panic!("{filter}: {refusal}"));
            assert_eq!(read, read.clone());
            match read.run(&input, Mode::Strict, &mut Steps::for_request()) {
                Ok(Answer::Values(outputs)) => assert!(!outputs.is_empty(), "{filter}"),
                Ok(Answer::Unanswered(_)) | Err(Failure::NoOrder(..)) => {}
                Err(failure) => panic!("{filter}: {failure}"),
            }
            for decision in [Decision::Allow, Decision::Ask, Decision::Deny] {
                lint(decision, &read);
            }
        });
    }
}

/// A value's depth takes no stack: what an agent sends isn't as shallow as a
/// filter.
#[test]
fn a_deep_value_is_compared_without_the_stack() {
    let depth = 1000;
    let deep = (0..depth).fold(Value::Null, |inner, _| json!([inner]));
    // Dropping it takes a stack of its own, so that is left to this thread.
    let input = std::sync::Arc::new(json!({"a": deep.clone(), "b": deep}));
    let given = input.clone();
    let same = on_a_small_stack(move || {
        let filter = Filter::read(".a == .b").expect("a filter");
        let mut steps = Steps::for_request();
        match filter.run(&given, Mode::Strict, &mut steps) {
            Ok(Answer::Values(outputs)) => outputs.iter().all(|output| output.is_true()),
            Ok(Answer::Unanswered(_)) | Err(_) => false,
        }
    });
    assert!(same);
}
