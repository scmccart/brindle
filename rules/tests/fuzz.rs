//! Random filters over random values (railway R5): reading and running one
//! always ends, within its steps, and never panics.

use brindle_rules::{Failure, Filter, Mode, Steps, Why};
use serde_json::{Value, json};

/// A small generator of its own, so that a failure comes back on each run.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() >> 16) as usize % bound
    }

    fn one<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len())]
    }
}

const NAMES: [&str; 5] = [".a", ".b", ".command", ".\"a b\"", ".[\"b\"]"];
const TEXTS: [&str; 6] = ["\"\"", "\"a\"", "\"cargo test\"", "\"\\u00e9\\n\"", "\"(((|\"", "\"\\\\\""];

/// A filter that a rule can have, `depth` levels deep at most.
fn filter(random: &mut Random, depth: usize) -> String {
    if depth == 0 {
        return match random.below(9) {
            0 => ".".into(),
            1 => random.one(&["0", "1", "2.5", "1e3", "18446744073709551615"]).into(),
            2 => random.one(&TEXTS).into(),
            3 => random.one(&["true", "false", "null"]).into(),
            4 => random.one(&["not", "type", "length", "ascii_downcase"]).into(),
            5 => format!("{}({})", random.one(&["startswith", "endswith", "contains"]), random.one(&TEXTS)),
            6 => random.one(&["runs(\"cargo test\")", "runs(\"a\")", "mentions(\"A\")", "mentions(\"test\")", "inside(.b)", "inside(\"/w\")"]).into(),
            _ => random.one(&NAMES).into(),
        };
    }
    let part = |random: &mut Random| {
        let depth = random.below(depth);
        filter(random, depth)
    };
    let left = part(random);
    match random.below(8) {
        0 => format!("({left})"),
        1 => format!("({left}){}", random.one(&["[]", "[0]", "[1]", ".a", "[][]", ".a[0].b"])),
        2 => format!("{}({left})", random.one(&["any", "all"])),
        _ => {
            let joint = random.one(&["|", ",", "//", "and", "or", "==", "!=", "<", "<=", ">", ">="]);
            format!("({left}) {joint} {}", part(random))
        }
    }
}

fn value(random: &mut Random, depth: usize) -> Value {
    let kinds = if depth == 0 { 6 } else { 9 };
    match random.below(kinds) {
        0 => Value::Null,
        1 => json!(random.below(2) == 0),
        2 => json!(random.below(3)),
        3 => json!(random.next() as i64),
        4 => json!(f64::from_bits(random.next())),
        5 => json!(random.one(&["", "a", "cargo test", "é\n", "A(b)"]).repeat(random.below(40))),
        6 | 7 => (0..random.below(6)).map(|_| value(random, depth - 1)).collect(),
        _ => {
            let fields = (0..random.below(6)).map(|_| {
                let name = random.one(&["a", "b", "a b", "command", "é"]).to_string();
                (name, value(random, depth - 1))
            });
            Value::Object(fields.collect())
        }
    }
}

#[test]
fn a_random_filter_over_a_random_value_ends_within_its_steps() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let (mut answered, mut failed, mut ran_out) = (0, 0, 0);
    // As for a request: filters share their steps until those are gone.
    let mut steps = Steps::for_request();
    for _ in 0..60_000 {
        let depth = 1 + random.below(6);
        let text = filter(&mut random, depth);
        let filter = match Filter::read(&text) {
            Ok(filter) => filter,
            Err(refusal) => {
                // The one thing wrong with it can be its size.
                let size = matches!(refusal.why, Why::TooLong | Why::TooNested | Why::TooManyOperators);
                assert!(size, "{text}: {refusal}");
                continue;
            }
        };
        // Now and then a long list, which takes many steps.
        let mut input = value(&mut random, 4);
        if random.below(5) == 0 {
            input = json!(vec![value(&mut random, 0); 5_000]);
        }
        if steps.left() == 0 {
            steps = Steps::for_request();
        }
        let before = steps.left();
        let mode = if random.below(2) == 0 { Mode::Strict } else { Mode::Lenient };
        match filter.run(&input, mode, &mut steps) {
            // Whatever it gave was paid for.
            Ok(outputs) => {
                answered += 1;
                assert!(outputs.len() <= before - steps.left(), "{text} on {input}");
            }
            Err(Failure::OutOfSteps) => {
                ran_out += 1;
                assert_eq!(steps.left(), 0, "{text} on {input}");
            }
            Err(Failure::Missing { .. } | Failure::InDoubt { .. }) => {
                failed += 1;
                assert_eq!(mode, Mode::Strict, "{text} on {input}");
            }
            Err(Failure::WrongKind { .. } | Failure::NoOrder(..)) => failed += 1,
        }
    }
    // Each end was reached, so none of this holds for nothing.
    assert!(answered > 1000 && failed > 1000 && ran_out > 5, "{answered} answered, {failed} failed, {ran_out} ran out");
}

/// The strict mode only takes answers away: it never gives another one, and
/// never one where the lenient mode fails.
#[test]
fn a_strict_answer_is_the_lenient_one() {
    let mut random = Random(0xD1B5_4A32_D192_ED03);
    let (mut same, mut missing) = (0, 0);
    for _ in 0..30_000 {
        let depth = 1 + random.below(4);
        let text = filter(&mut random, depth);
        let Ok(filter) = Filter::read(&text) else { continue };
        let input = json!({
            "a": value(&mut random, 1),
            "b": random.one(&["/w", "a", "/w/a"]),
            "command": random.one(&["cargo test", "a; b", "a"]),
            "cwd": "/w",
            "paths": (0..random.below(3)).map(|_| random.one(&["/w/a", "b", "/etc/a", "../a", "/w/.a"])).collect::<Vec<_>>(),
        });
        let input = if random.below(2) == 0 { input } else { value(&mut random, 2) };
        let run = |mode| {
            let mut steps = Steps::for_request();
            // An output has no equality of its own; its form says all of it.
            let given = filter.run(&input, mode, &mut steps).map(|outputs| format!("{outputs:?}"));
            (given, steps.left())
        };
        let (strict, lenient) = (run(Mode::Strict), run(Mode::Lenient));
        if let Err(Failure::Missing { .. } | Failure::InDoubt { .. }) = strict.0 {
            missing += 1;
        } else {
            same += 1;
            assert_eq!(strict, lenient, "{text} on {input}");
        }
    }
    assert!(same > 1000 && missing > 1000, "{same} the same, {missing} missing");
}

/// Pieces of jq in any order, most of which is nothing.
#[test]
fn random_pieces_of_jq_are_read_or_refused() {
    const PIECES: [&str; 88] = [
        ".", ".a", ".command", "a", "[", "]", "(", ")", "{", "}", "|", ",", " and ", " or ", " not ", "==", "!=", "<",
        ">=", "\"", "\"a\"", "\\", "\\(", "\\\"", "\\u12", "\\u0041", "$", "$x", " as ", " def ", ":", ";", "if ",
        " then ", " elif ", " else ", " end", "reduce ", "foreach ", "label ", "break ", "try ", "catch ", "?", "//",
        "|=", "//=", "=", "1", "1.", "1e999", "-", "0x", "@", "@base64 ", "é", "\u{202e}", "\0", "#", "\n", "\r",
        "import ", "include ", "module ", "..", "...", "runs", "startswith", "startswith(\"a\")", "any", "any(", "all(",
        "length", "type", "true", "null", "[]", "[0]", "[1:2]", "[-1]", "::", "%", "*", "+", "&", "'", " ", "\u{a0}",
    ];
    let mut random = Random(0x2545_F491_4F6C_DD1D);
    let input = json!({"a": [1, "x", null], "command": "cargo test"});
    let mut read = 0;
    for _ in 0..150_000 {
        let text: String = (0..1 + random.below(24)).map(|_| random.one(&PIECES)).collect();
        match Filter::read(&text) {
            Ok(filter) => {
                read += 1;
                let _ = filter.run(&input, Mode::Strict, &mut Steps::for_request());
            }
            Err(refusal) => {
                assert!((1..=text.chars().count() + 1).contains(&refusal.place), "{text:?}: {refusal}");
                assert!(!refusal.to_string().contains(char::is_control), "{text:?}: {refusal}");
            }
        }
    }
    assert!(read > 1000, "{read} were read");
}
