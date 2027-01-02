//! Random filters over random values (railway R5): reading and running one
//! always ends, within its steps, and never panics.

use brindle_rules::{
    Answer, Asked, Decision, Facts, Failure, Filter, ListForm, Location, McpTool, Mode, Offered, OptionKind, PatternSaid, Reading,
    Request, RuleForm, RuleSet, Shell, ShellSaid, Steps, TerminalCommand, ToolKind, Unanswered, Verdict, Why, decide, lint, suggest,
};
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
            Ok(Answer::Values(outputs)) => {
                answered += 1;
                assert!(outputs.len() <= before - steps.left(), "{text} on {input}");
            }
            Err(Failure::OutOfSteps) => {
                ran_out += 1;
                assert_eq!(steps.left(), 0, "{text} on {input}");
            }
            Ok(Answer::Unanswered(unanswered)) => {
                failed += 1;
                let is_doubt = matches!(unanswered, Unanswered::InDoubt { .. });
                assert!(mode == Mode::Strict || is_doubt, "{text} on {input}");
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
            let given = filter.run(&input, mode, &mut steps).map(|answer| match answer {
                Answer::Values(outputs) => Some(format!("{outputs:?}")),
                Answer::Unanswered(_) => None,
            });
            (given, steps.left())
        };
        let (strict, lenient) = (run(Mode::Strict), run(Mode::Lenient));
        // What one can't tell, the other can't either.
        assert!(lenient.0 != Ok(None) || strict.0 == Ok(None), "{text} on {input}");
        if strict.0 == Ok(None) {
            missing += 1;
        } else {
            same += 1;
            assert_eq!(strict, lenient, "{text} on {input}");
        }
    }
    assert!(same > 1000 && missing > 1000, "{same} the same, {missing} missing");
}

/// An `allow` filter that has no `null` and no `//`, and looks at no object as
/// a whole.
fn plain_filter(random: &mut Random, depth: usize) -> String {
    const VALUES: [&str; 9] = [
        ".kind", ".command", ".title", ".cwd", ".mcp.server", ".rawInput.a", ".rawInput.b.c", ".rawInput.list[0]", ".paths[0]",
    ];
    const LISTS: [&str; 3] = [".paths", ".rawInput.list", ".rawInput.empty"];
    const TESTS: [&str; 9] = [
        ". == \"/w/a\"", ". != \"a\"", "startswith(\"/w\")", "contains(\"a\")", "endswith(\"t\") | not", "length < 5", "type == \"string\"",
        "not", ". < \"b\"",
    ];
    if depth == 0 {
        return match random.below(8) {
            0 => format!("({} | {}({}))", random.one(&LISTS), random.one(&["any", "all"]), random.one(&TESTS)),
            1 => format!("({}[] | {})", random.one(&LISTS), random.one(&TESTS)),
            2 => format!("(.locations | {}(.path | {}))", random.one(&["any", "all"]), random.one(&TESTS)),
            3 => random.one(&["runs(\"cargo\")", "runs(\"rm\")", "mentions(\"test\")", "inside(.cwd)", "inside(.rawInput.b.c)", "true", "false"]).into(),
            4 => format!("({} {} {})", random.one(&VALUES), random.one(&["==", "!=", "<", ">="]), random.one(&VALUES)),
            5 => format!("({} | length < 3)", random.one(&LISTS)),
            _ => format!("({} | {})", random.one(&VALUES), random.one(&TESTS)),
        };
    }
    let mut part = || plain_filter(random, depth - 1);
    let (left, right) = (part(), part());
    match random.below(6) {
        0 => format!("({left} | not)"),
        1 => format!("({left} == false)"),
        2 => format!("({left}, {right})"),
        3 => format!("({left} == {right})"),
        4 => format!("({left} or {right})"),
        _ => format!("({left} and {right})"),
    }
}

/// Taking a field away from a request never makes a match of an `allow` rule:
/// what isn't there can't be what allows it. This holds for every filter with
/// no `null` and no `//`, that looks at no object as a whole, and for every
/// field but `directory`, without which a command runs in the session's.
#[test]
fn a_field_taken_away_never_makes_an_allow() {
    let mut random = Random(0x0F1E_2D3C_4B5A_6978);
    let matches = |filter: &Filter, request: &Value| match filter.run(request, Mode::Strict, &mut Steps::for_request()) {
        Ok(Answer::Values(values)) => !values.is_empty() && values.iter().all(|value| value.is_true()),
        Ok(Answer::Unanswered(_)) | Err(_) => false,
    };
    let (mut kept, mut lost, mut never) = (0, 0, 0);
    for _ in 0..60_000 {
        let depth = random.below(4);
        let text = plain_filter(&mut random, depth);
        let filter = match Filter::read(&text) {
            Ok(filter) => filter,
            Err(refusal) if refusal.why == Why::TooNested => continue,
            Err(refusal) => panic!("{text}: {refusal}"),
        };
        let request = json!({
            "kind": random.one(&["edit", "execute"]), "command": random.one(&["cargo test", "rm a", "a; b"]),
            "directory": "/w", "cwd": "/w", "title": random.one(&["a", "/w/a"]),
            "paths": (0..random.below(3)).map(|_| random.one(&["/w/a", "/etc/a", "a"])).collect::<Vec<_>>(),
            "locations": (0..random.below(3)).map(|_| json!({"path": random.one(&["/w/a", "b"]), "line": 1})).collect::<Vec<_>>(),
            "mcp": {"server": "a", "tool": "b"},
            "rawInput": {"a": random.one(&["a", "b", ""]), "b": {"c": random.one(&["/w", "/w/a"])}, "list": ["a", "/w/t"], "empty": []},
        });
        const FIELDS: [&str; 17] = [
            "/kind", "/command", "/cwd", "/title", "/paths", "/locations", "/locations/0/path", "/locations/1/path", "/mcp", "/mcp/server",
            "/rawInput", "/rawInput/a", "/rawInput/b", "/rawInput/b/c", "/rawInput/list", "/rawInput/empty", "/rawInput/list/0",
        ];
        let field = random.one(&FIELDS);
        let mut without = request.clone();
        let gone = random.below(2) == 0;
        let (holder, name) = field.rsplit_once('/').expect("a field");
        match without.pointer_mut(holder) {
            Some(Value::Object(fields)) if gone => drop(fields.remove(name)),
            Some(_) => match without.pointer_mut(field) {
                Some(value) => *value = Value::Null,
                None => continue,
            },
            None => continue,
        }
        match (matches(&filter, &request), matches(&filter, &without)) {
            (true, true) => kept += 1,
            (true, false) => lost += 1,
            (false, false) => never += 1,
            (false, true) => panic!("{text} matches {without}, without {field}, and not {request}"),
        }
    }
    assert!(kept > 1000 && lost > 1000 && never > 1000, "{kept} kept, {lost} lost, {never} never");
}

/// Moving the words after a command's program never takes it out of a rule
/// that names some of them: neither a `runs(…) | not` nor a rule beside a
/// `deny` or an `ask` of `runs(…)` allows it then.
#[test]
fn words_in_another_order_never_make_an_allow() {
    const PROGRAMS: [&str; 5] = ["git", "cargo", "rm", "docker", "npm"];
    const WORDS: [&str; 14] = [
        "push", "test", "origin", "--force", "-f", "-rf", "--release", "-p", "app", "a/b", "'a b'", "--to=x", "+main", "x:y",
    ];
    let mut random = Random(0x3C6E_F372_FE94_F82B);
    let (mut moved, mut same) = (0, 0);
    for _ in 0..20_000 {
        let program = random.one(&PROGRAMS);
        let mut words: Vec<&str> = (0..1 + random.below(5)).map(|_| random.one(&WORDS)).collect();
        let named = [&[program], &words[..random.below(words.len() + 1)]].concat().join(" ");
        for at in (1..words.len()).rev() {
            words.swap(at, random.below(at + 1));
        }
        // And one more, anywhere.
        if random.below(2) == 0 {
            words.insert(random.below(words.len() + 1), random.one(&WORDS));
        }
        let command = [&[program], &words[..]].concat().join(" ");
        if command.starts_with(&named) { same += 1 } else { moved += 1 }
        let request = Request::new(Facts {
            reading: Reading::Whole,
            asked: Asked::ForTheFirstTime,
            title: String::new(),
            kind: ToolKind::Execute,
            earlier_kind: None,
            raw_input: Some(json!({"command": command})),
            earlier_input: None,
            terminal: None,
            shell: ShellSaid::ByTheTool(Shell::Unknown),
            pattern: PatternSaid::MayBePaths,
            locations: Vec::new(),
            changes: Vec::new(),
            mcp: None,
            earlier_mcp: None,
            options: vec![
                Offered { kind: OptionKind::AllowOnce, id: Some("yes".into()) },
                Offered { kind: OptionKind::RejectOnce, id: Some("no".into()) },
            ],
            profile: "Agent".into(),
            cwd: "/w".into(),
            worktrees: Vec::new(),
            host: "local".into(),
            own: Vec::new(),
        });
        assert!(request.act().is_ok(), "{command}");
        let quoted = Value::from(named.as_str());
        let rule = |decision, when: String| RuleForm { number: 1, name: None, decision, when };
        for rules in [
            vec![rule(Decision::Allow, format!("runs({quoted}) | not"))],
            vec![rule(Decision::Deny, format!("runs({quoted})")), rule(Decision::Allow, "true".into())],
            vec![rule(Decision::Ask, format!("runs({quoted})")), rule(Decision::Allow, "true".into())],
        ] {
            let (rules, faults) = RuleSet::compile(ListForm::Ready(rules), ListForm::Ready(Vec::new()));
            assert_eq!(faults, []);
            let verdict = decide(&rules, &request).verdict;
            assert!(!matches!(verdict, Verdict::Allow { .. }), "{named} and {command}: {verdict:?}");
        }
    }
    assert!(moved > 1000 && same > 1000, "{moved} moved, {same} the same");
}

/// Whatever an agent sends, a request is made of it, decided, and given its
/// suggestions, each of which allows it.
#[test]
fn a_random_request_is_decided_and_each_suggestion_allows_it() {
    const KINDS: [ToolKind; 10] = [
        ToolKind::Read, ToolKind::Edit, ToolKind::Delete, ToolKind::Move, ToolKind::Search, ToolKind::Execute, ToolKind::Think,
        ToolKind::Fetch, ToolKind::SwitchMode, ToolKind::Other,
    ];
    const WORDS: [&str; 24] = [
        "cargo", "test", " ", " ", "\"", "'", "\\", "\\(", "|", "2>&1", "é", "\n", "/w/a", "../b", "C:\\w", "~/.config/brindle/a", " && ", "; ",
        "ls a", "pwd", "cd /w", " | tail -5", "\"C:\\\\Program Files\\\\PowerShell\\\\7\\\\pwsh.exe\" -Command ", "'ls a'",
    ];
    const SHELLS: [ShellSaid; 4] = [
        ShellSaid::ByTheTool(Shell::Unknown), ShellSaid::ByTheTool(Shell::PowerShell), ShellSaid::ByTheTool(Shell::Bash), ShellSaid::ByCodexsWrapper,
    ];
    let mut random = Random(0x1234_5678_9ABC_DEF1);
    let (mut suggested, mut allowed) = (0, 0);
    for _ in 0..40_000 {
        let text = |random: &mut Random| (0..random.below(6)).map(|_| random.one(&WORDS)).collect::<String>();
        let input = |random: &mut Random| match random.below(4) {
            0 => None,
            1 => Some(value(random, 2)),
            _ => {
                let name = random.one(&["command", "CommandLine", "file_path", "path", "url", "cwd", "notebook_path", "pattern", "query"]);
                Some(json!({name: text(random), "description": "a"}))
            }
        };
        let facts = Facts {
            reading: Reading::Whole,
            asked: Asked::ForTheFirstTime,
            title: text(&mut random),
            kind: KINDS[random.below(KINDS.len())],
            raw_input: input(&mut random),
            earlier_input: input(&mut random),
            earlier_kind: (random.below(8) == 0).then(|| KINDS[random.below(KINDS.len())]),
            terminal: (random.below(8) == 0).then(|| TerminalCommand { text: text(&mut random), directory: None }),
            shell: SHELLS[random.below(SHELLS.len())],
            pattern: if random.below(2) == 0 { PatternSaid::Text } else { PatternSaid::MayBePaths },
            locations: (0..random.below(3)).map(|_| Location { path: text(&mut random), line: None }).collect(),
            changes: (0..random.below(2)).map(|_| text(&mut random)).collect(),
            mcp: (random.below(5) == 0).then(|| McpTool { server: text(&mut random), tool: text(&mut random) }),
            earlier_mcp: None,
            options: vec![
                Offered { kind: OptionKind::AllowOnce, id: Some("yes".into()) },
                Offered { kind: OptionKind::RejectOnce, id: Some("no".into()) },
            ],
            profile: "Agent".into(),
            cwd: random.one(&["/w", "C:\\w", "", "/home/u"]).into(),
            worktrees: (0..random.below(3)).map(|_| text(&mut random)).collect(),
            host: "local".into(),
            own: vec!["/home/u/.config/brindle".into()],
        };
        let request = Request::new(facts);
        let suggestions = suggest(&request);
        assert!(suggestions.is_empty() || request.act().is_ok());
        suggested += suggestions.len();
        let rules = suggestions.into_iter().map(|one| one.filter).chain([filter(&mut random, 2)]);
        for when in rules.collect::<Vec<_>>() {
            let rule = |decision| RuleForm { number: 1, name: None, decision, when: when.clone() };
            let (rules, _) = RuleSet::compile(ListForm::Ready(vec![rule(Decision::Allow)]), ListForm::Ready(Vec::new()));
            if let Verdict::Allow { rule, .. } = decide(&rules, &request).verdict {
                allowed += 1;
                lint(rule.decision, &rule.filter);
                assert!(request.act().is_ok(), "{when} on {request:?}");
            }
            // Beside the same filter as a `deny`, nothing is allowed.
            let (rules, _) = RuleSet::compile(ListForm::Ready(vec![rule(Decision::Allow)]), ListForm::Ready(vec![rule(Decision::Deny)]));
            assert!(!matches!(decide(&rules, &request).verdict, Verdict::Allow { .. }), "{when} on {request:?}");
        }
    }
    assert!(suggested > 1000 && allowed >= suggested, "{suggested} suggested, {allowed} allowed");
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
