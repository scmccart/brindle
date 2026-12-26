//! What a filter gives for a value, in counted steps (OpenSpec change
//! `agents-permission-rules`, decision 1).
//!
//! A step is one part of a filter run once, one item of a list or an object
//! looked at, or up to 64 bytes of a text read or copied. All of the work and
//! all of the memory is paid for in steps, so a bound on them bounds both.
//! How deep [`give`] calls itself is bounded by the filter's own depth, which
//! reading it bounds; a value's depth doesn't matter, since [`same`] walks two
//! of them with a list of its own.

use std::cmp::Ordering;
use std::fmt;

use serde_json::{Number, Value};

use crate::filter::{Comparison, Filter, Function, Join, Node, Step};

/// The steps that all rules together have for one request. They take about
/// 2 ms, and 10 ms for the texts and searches that are slowest.
const REQUEST: usize = 200_000;

/// The bytes of a text that one step pays for.
const PIECE: usize = 64;

/// The steps that are left for a request. Every rule of the request takes
/// from the same ones.
#[derive(Debug)]
pub struct Steps {
    left: usize,
}

impl Steps {
    /// The steps for one request, all its rules together.
    pub fn for_request() -> Steps {
        Steps { left: REQUEST }
    }

    /// How many are left. None are once a filter has run out of them, so no
    /// later one runs either.
    pub fn left(&self) -> usize {
        self.left
    }

    fn spend(&mut self, steps: usize) -> Result<(), Failure> {
        match self.left.checked_sub(steps) {
            Some(left) => {
                self.left = left;
                Ok(())
            }
            None => {
                self.left = 0;
                Err(Failure::OutOfSteps)
            }
        }
    }

    fn read(&mut self, bytes: usize) -> Result<(), Failure> {
        self.spend(bytes.div_ceil(PIECE))
    }
}

/// Why a filter gave no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The request's steps ran out.
    OutOfSteps,
    /// A part of the filter got a value it does nothing with.
    WrongKind { part: &'static str, got: Kind },
    /// Two values that have no order.
    NoOrder(Kind, Kind),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::OutOfSteps => write!(f, "the rules took too many steps for one request"),
            Failure::WrongKind { part, got } => write!(f, "`{part}` can't be used on {}", got.named()),
            Failure::NoOrder(left, right) => {
                write!(f, "{} and {} can't be put in order", left.named(), right.named())
            }
        }
    }
}

/// What kind of value one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Null,
    Boolean,
    Number,
    Text,
    List,
    Object,
}

impl Kind {
    fn of(value: &Value) -> Kind {
        match value {
            Value::Null => Kind::Null,
            Value::Bool(_) => Kind::Boolean,
            Value::Number(_) => Kind::Number,
            Value::String(_) => Kind::Text,
            Value::Array(_) => Kind::List,
            Value::Object(_) => Kind::Object,
        }
    }

    /// The word that jq's `type` gives.
    fn word(self) -> &'static str {
        match self {
            Kind::Null => "null",
            Kind::Boolean => "boolean",
            Kind::Number => "number",
            Kind::Text => "string",
            Kind::List => "array",
            Kind::Object => "object",
        }
    }

    fn named(self) -> &'static str {
        match self {
            Kind::Null => "null",
            Kind::Boolean => "true or false",
            Kind::Number => "a number",
            Kind::Text => "a text",
            Kind::List => "a list",
            Kind::Object => "an object",
        }
    }
}

/// One value that a filter gave.
#[derive(Debug)]
pub struct Output<'a>(Held<'a>);

#[derive(Debug)]
enum Held<'a> {
    /// A part of what the filter was run on, or a literal of its own.
    Given(&'a Value),
    /// One that running it made: null, a boolean, a number, or a text, never
    /// a list or an object. So a value with parts is never copied.
    Made(Value),
}

impl<'a> Output<'a> {
    /// Whether this is `true`, the one value by which a rule matches. No
    /// other counts, however true jq takes it to be.
    pub fn is_true(&self) -> bool {
        *self.value() == Value::Bool(true)
    }

    fn given(value: &'a Value) -> Output<'a> {
        Output(Held::Given(value))
    }

    fn made(value: impl Into<Value>) -> Output<'a> {
        Output(Held::Made(value.into()))
    }

    fn value(&self) -> &Value {
        match &self.0 {
            Held::Given(value) => value,
            Held::Made(value) => value,
        }
    }

    fn kind(&self) -> Kind {
        Kind::of(self.value())
    }

    /// Whether jq takes this for true: all but `null` and `false`.
    fn holds(&self) -> bool {
        !matches!(self.value(), Value::Null | Value::Bool(false))
    }

    /// The text this is, or `None` for null, which the functions of a text
    /// take too. `part` names the function in a failure.
    fn text(&self, part: &'static str) -> Result<Option<&str>, Failure> {
        match self.value() {
            Value::String(text) => Ok(Some(text)),
            Value::Null => Ok(None),
            Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => self.wrong(part),
        }
    }

    /// The items of the list or the values of the object that this is.
    fn items(&self, part: &'static str) -> Result<Box<dyn Iterator<Item = &'a Value> + 'a>, Failure> {
        match self.0 {
            Held::Given(Value::Array(items)) => Ok(Box::new(items.iter())),
            Held::Given(Value::Object(fields)) => Ok(Box::new(fields.values())),
            Held::Given(_) | Held::Made(_) => self.wrong(part),
        }
    }

    fn wrong<T>(&self, part: &'static str) -> Result<T, Failure> {
        Err(Failure::WrongKind { part, got: self.kind() })
    }

    fn copy(&self, steps: &mut Steps) -> Result<Output<'a>, Failure> {
        match &self.0 {
            Held::Given(value) => Ok(Output::given(value)),
            Held::Made(value) => {
                if let Value::String(text) = value {
                    steps.read(text.len())?;
                }
                Ok(Output::made(value.clone()))
            }
        }
    }
}

impl Filter {
    /// Every value this gives for `input`, in order, or why it gave no answer.
    /// `steps` are the request's, shared by all its rules.
    pub fn run<'a>(&'a self, input: &'a Value, steps: &mut Steps) -> Result<Vec<Output<'a>>, Failure> {
        all_of(&self.0, &Output::given(input), steps)
    }
}

fn all_of<'a>(node: &'a Node, input: &Output<'a>, steps: &mut Steps) -> Result<Vec<Output<'a>>, Failure> {
    let mut out = Vec::new();
    give(node, input, steps, &mut out)?;
    Ok(out)
}

/// Puts what `node` gives for `input` after what is in `out`. It calls itself
/// for the parts of `node`, so what each part needs is in a function of its
/// own, off the stack while the next one runs.
fn give<'a>(node: &'a Node, input: &Output<'a>, steps: &mut Steps, out: &mut Vec<Output<'a>>) -> Result<(), Failure> {
    steps.spend(1)?;
    match node {
        Node::Input => {
            let copy = input.copy(steps)?;
            out.push(copy);
            Ok(())
        }
        Node::Literal(value) => {
            out.push(Output::given(value));
            Ok(())
        }
        Node::At(from, path) => {
            let from = all_of(from, input, steps)?;
            follow_all(path, from, steps, out)
        }
        Node::Join(left, Join::Comma, right) => {
            give(left, input, steps, out)?;
            give(right, input, steps, out)
        }
        Node::Join(left, Join::Pipe, right) => {
            for value in all_of(left, input, steps)? {
                give(right, &value, steps, out)?;
            }
            Ok(())
        }
        Node::Join(left, Join::Alternative, right) => {
            if !keep_holding(all_of(left, input, steps)?, steps, out)? {
                give(right, input, steps, out)?;
            }
            Ok(())
        }
        Node::Join(left, Join::And, right) => logic(left, right, true, input, steps, out),
        Node::Join(left, Join::Or, right) => logic(left, right, false, input, steps, out),
        Node::Compare(left, comparison, right) => {
            let left = all_of(left, input, steps)?;
            let right = all_of(right, input, steps)?;
            compare_all(&left, *comparison, &right, steps, out)
        }
        Node::Call(Function::Any(filter)) => some(filter, "any", true, input, steps, out),
        Node::Call(Function::All(filter)) => some(filter, "all", false, input, steps, out),
        Node::Call(
            function @ (Function::Not
            | Function::Type
            | Function::Length
            | Function::Downcase
            | Function::StartsWith(_)
            | Function::EndsWith(_)
            | Function::Contains(_)),
        ) => {
            let value = plain(function, input, steps)?;
            out.push(value);
            Ok(())
        }
    }
}

fn follow_all<'a>(
    path: &[Step],
    from: Vec<Output<'a>>,
    steps: &mut Steps,
    out: &mut Vec<Output<'a>>,
) -> Result<(), Failure> {
    let mut now = from;
    for step in path {
        let mut next = Vec::new();
        for value in &now {
            follow(step, value, steps, &mut next)?;
        }
        now = next;
    }
    out.append(&mut now);
    Ok(())
}

fn follow<'a>(step: &Step, value: &Output<'a>, steps: &mut Steps, out: &mut Vec<Output<'a>>) -> Result<(), Failure> {
    steps.spend(1)?;
    let found = match step {
        Step::Each => {
            for item in value.items(".[]")? {
                steps.spend(1)?;
                out.push(Output::given(item));
            }
            return Ok(());
        }
        Step::Key(name) => {
            steps.read(name.len())?;
            match value.0 {
                Held::Given(Value::Object(fields)) => fields.get(name),
                Held::Given(Value::Null) | Held::Made(Value::Null) => None,
                Held::Given(_) | Held::Made(_) => return value.wrong(".name"),
            }
        }
        Step::Index(index) => match value.0 {
            Held::Given(Value::Array(items)) => usize::try_from(*index).ok().and_then(|index| items.get(index)),
            Held::Given(Value::Null) | Held::Made(Value::Null) => None,
            Held::Given(_) | Held::Made(_) => return value.wrong(".[0]"),
        },
    };
    out.push(found.map_or(Output::made(Value::Null), Output::given));
    Ok(())
}

/// Moves what holds of `values` to `out`, and says whether anything did.
fn keep_holding<'a>(values: Vec<Output<'a>>, steps: &mut Steps, out: &mut Vec<Output<'a>>) -> Result<bool, Failure> {
    steps.spend(values.len())?;
    let before = out.len();
    out.extend(values.into_iter().filter(Output::holds));
    Ok(out.len() > before)
}

/// `and` when `goes_on` is true, else `or`: the right side is run for each
/// value of the left that doesn't settle it.
fn logic<'a>(
    left: &'a Node,
    right: &'a Node,
    goes_on: bool,
    input: &Output<'a>,
    steps: &mut Steps,
    out: &mut Vec<Output<'a>>,
) -> Result<(), Failure> {
    for value in all_of(left, input, steps)? {
        steps.spend(1)?;
        if value.holds() != goes_on {
            out.push(Output::made(!goes_on));
            continue;
        }
        let first = out.len();
        give(right, input, steps, out)?;
        steps.spend(out.len() - first)?;
        for value in &mut out[first..] {
            *value = Output::made(value.holds());
        }
    }
    Ok(())
}

/// `any` when `wanted` is true, else `all`: whether some item's filter gives a
/// value that settles it, and if so no later item is looked at.
fn some<'a>(
    filter: &'a Node,
    part: &'static str,
    wanted: bool,
    input: &Output<'a>,
    steps: &mut Steps,
    out: &mut Vec<Output<'a>>,
) -> Result<(), Failure> {
    for item in input.items(part)? {
        steps.spend(1)?;
        let values = all_of(filter, &Output::given(item), steps)?;
        if values.iter().any(|value| value.holds() == wanted) {
            out.push(Output::made(wanted));
            return Ok(());
        }
    }
    out.push(Output::made(!wanted));
    Ok(())
}

/// The functions that run no filter.
fn plain<'a>(function: &Function, input: &Output<'a>, steps: &mut Steps) -> Result<Output<'a>, Failure> {
    match function {
        Function::Not => Ok(Output::made(!input.holds())),
        Function::Type => Ok(Output::made(input.kind().word())),
        Function::Length => length(input, steps).map(Output::made),
        Function::Downcase => match input.text("ascii_downcase")? {
            Some(text) => {
                steps.read(text.len())?;
                Ok(Output::made(text.to_ascii_lowercase()))
            }
            None => input.wrong("ascii_downcase"),
        },
        Function::StartsWith(start) => {
            let text = input.text("startswith")?.unwrap_or_default();
            steps.read(start.len().min(text.len()))?;
            Ok(Output::made(input.kind() == Kind::Text && text.starts_with(start)))
        }
        Function::EndsWith(end) => {
            let text = input.text("endswith")?.unwrap_or_default();
            steps.read(end.len().min(text.len()))?;
            Ok(Output::made(input.kind() == Kind::Text && text.ends_with(end)))
        }
        Function::Contains(part) => {
            let text = input.text("contains")?.unwrap_or_default();
            steps.read(part.len() + text.len())?;
            Ok(Output::made(input.kind() == Kind::Text && text.contains(part)))
        }
        // `give` runs these.
        Function::Any(_) => input.wrong("any"),
        Function::All(_) => input.wrong("all"),
    }
}

fn length(input: &Output<'_>, steps: &mut Steps) -> Result<usize, Failure> {
    match input.value() {
        Value::Null => Ok(0),
        Value::String(text) => {
            steps.read(text.len())?;
            Ok(text.chars().count())
        }
        Value::Array(items) => Ok(items.len()),
        Value::Object(fields) => Ok(fields.len()),
        Value::Bool(_) | Value::Number(_) => input.wrong("length"),
    }
}

fn compare_all<'a>(
    left: &[Output<'a>],
    comparison: Comparison,
    right: &[Output<'a>],
    steps: &mut Steps,
    out: &mut Vec<Output<'a>>,
) -> Result<(), Failure> {
    for right in right {
        for left in left {
            let (left, right) = (left.value(), right.value());
            let holds = match comparison {
                Comparison::Equal => same(left, right, steps)?,
                Comparison::NotEqual => !same(left, right, steps)?,
                Comparison::Less => order(left, right, steps)?.is_lt(),
                Comparison::LessOrEqual => order(left, right, steps)?.is_le(),
                Comparison::Greater => order(left, right, steps)?.is_gt(),
                Comparison::GreaterOrEqual => order(left, right, steps)?.is_ge(),
            };
            out.push(Output::made(holds));
        }
    }
    Ok(())
}

/// Whether two values are the same, whatever is in them.
fn same(left: &Value, right: &Value, steps: &mut Steps) -> Result<bool, Failure> {
    let mut pairs = vec![(left, right)];
    while let Some((left, right)) = pairs.pop() {
        steps.spend(1)?;
        let same = match (left, right) {
            (Value::Null, Value::Null) => true,
            (Value::Bool(left), Value::Bool(right)) => left == right,
            (Value::Number(left), Value::Number(right)) => number_order(left, right) == Some(Ordering::Equal),
            (Value::String(left), Value::String(right)) => {
                left.len() == right.len() && {
                    steps.read(left.len())?;
                    left == right
                }
            }
            (Value::Array(left), Value::Array(right)) => {
                left.len() == right.len() && {
                    steps.spend(left.len())?;
                    pairs.extend(left.iter().zip(right));
                    true
                }
            }
            (Value::Object(left), Value::Object(right)) => {
                left.len() == right.len() && {
                    let mut named = true;
                    for (name, value) in left {
                        steps.spend(1)?;
                        steps.read(name.len())?;
                        match right.get(name) {
                            Some(other) => pairs.push((value, other)),
                            None => {
                                named = false;
                                break;
                            }
                        }
                    }
                    named
                }
            }
            _ => false,
        };
        if !same {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The order of two numbers, or of two texts by their characters.
fn order(left: &Value, right: &Value, steps: &mut Steps) -> Result<Ordering, Failure> {
    steps.spend(1)?;
    let order = match (left, right) {
        (Value::Number(left), Value::Number(right)) => number_order(left, right),
        (Value::String(left), Value::String(right)) => {
            steps.read(left.len().min(right.len()))?;
            Some(left.cmp(right))
        }
        _ => None,
    };
    order.ok_or(Failure::NoOrder(Kind::of(left), Kind::of(right)))
}

/// The order of two numbers, whole ones exactly: as floats, two that differ
/// above 2^53 could be one.
fn number_order(left: &Number, right: &Number) -> Option<Ordering> {
    match (whole(left), whole(right)) {
        (Some(left), Some(right)) => Some(left.cmp(&right)),
        _ => left.as_f64()?.partial_cmp(&right.as_f64()?),
    }
}

/// The whole number that this is, `1.0` included.
fn whole(number: &Number) -> Option<i128> {
    if let Some(whole) = number.as_i64() {
        return Some(whole.into());
    }
    if let Some(whole) = number.as_u64() {
        return Some(whole.into());
    }
    // A float that isn't whole is below 2^53, and one up to 1e38 fits.
    let float = number.as_f64()?;
    (float.fract() == 0.0 && float.abs() < 1e38).then_some(float as i128)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn run(filter: &str, input: &Value, steps: &mut Steps) -> Result<Vec<Value>, Failure> {
        let filter = Filter::read(filter).unwrap_or_else(|refusal| panic!("{filter}: {refusal}"));
        let outputs = filter.run(input, steps)?;
        Ok(outputs.iter().map(|output| output.value().clone()).collect())
    }

    #[track_caller]
    fn gives(filter: &str, input: Value, wanted: &[Value]) {
        assert_eq!(run(filter, &input, &mut Steps::for_request()).as_deref(), Ok(wanted), "{filter} on {input}");
    }

    #[track_caller]
    fn fails(filter: &str, input: Value, part: &'static str, got: Kind) {
        let failure = Failure::WrongKind { part, got };
        assert_eq!(run(filter, &input, &mut Steps::for_request()), Err(failure), "{filter} on {input}");
    }

    /// How many steps `filter` takes.
    #[track_caller]
    fn steps_of(filter: &str, input: &Value) -> usize {
        let mut steps = Steps::for_request();
        run(filter, input, &mut steps).unwrap_or_else(|failure| panic!("{filter}: {failure}"));
        REQUEST - steps.left()
    }

    #[test]
    fn a_literal_and_the_input_give_themselves() {
        for literal in [json!(null), json!(true), json!(1), json!(1.5), json!("a")] {
            gives(&literal.to_string(), json!("in"), std::slice::from_ref(&literal));
        }
        gives(".", json!({"a": [1]}), &[json!({"a": [1]})]);
    }

    #[test]
    fn a_path_goes_to_a_part_or_null() {
        let input = json!({"a": {"b c": 1}, "l": [10, 11]});
        gives(r#".a."b c""#, input.clone(), &[json!(1)]);
        gives(".none", input.clone(), &[json!(null)]);
        gives(".none.more[0]", input.clone(), &[json!(null)]);
        gives(".l[1]", input.clone(), &[json!(11)]);
        gives(".l[2]", input.clone(), &[json!(null)]);
        gives(".l[]", input.clone(), &[json!(10), json!(11)]);
        gives(".a[]", input.clone(), &[json!(1)]);
        gives("(.l, .l)[0]", input.clone(), &[json!(10), json!(10)]);
        fails(".l.a", input.clone(), ".name", Kind::List);
        fails(".a[0]", input.clone(), ".[0]", Kind::Object);
        fails(".none[]", input.clone(), ".[]", Kind::Null);
        fails(".l[0].a", input.clone(), ".name", Kind::Number);
        fails("(.a | type).b", input.clone(), ".name", Kind::Text);
        fails("(.a | type)[]", input, ".[]", Kind::Text);
    }

    #[test]
    fn a_pipe_runs_the_right_side_for_each_value() {
        gives(".[] | . == 2", json!([1, 2]), &[json!(false), json!(true)]);
        gives("1, 2 | ., 0", json!(null), &[json!(1), json!(0), json!(2), json!(0)]);
        gives(".[] | .a", json!([]), &[]);
    }

    #[test]
    fn an_alternative_gives_what_holds_or_the_right_side() {
        gives(".a // 1", json!({"a": 0}), &[json!(0)]);
        gives(".a // 1", json!({"a": false}), &[json!(1)]);
        gives(".a // 1", json!({}), &[json!(1)]);
        gives("(null, 2, false, 3) // 1", json!(null), &[json!(2), json!(3)]);
        gives(".[] // 1", json!([]), &[json!(1)]);
        // An error on the left isn't hidden.
        fails(".a.b // true", json!({"a": 1}), ".name", Kind::Number);
    }

    #[test]
    fn logic_takes_each_value_and_stops_where_it_is_settled() {
        for (left, right) in [(true, true), (true, false), (false, true), (false, false)] {
            gives(&format!("{left} and {right}"), json!(null), &[json!(left && right)]);
            gives(&format!("{left} or {right}"), json!(null), &[json!(left || right)]);
        }
        // All but null and false hold, and the answer is a boolean.
        gives("0 and \"\"", json!(null), &[json!(true)]);
        gives("null or 0", json!(null), &[json!(true)]);
        gives("(true, false) and (true, false)", json!(null), &[json!(true), json!(false), json!(false)]);
        gives("(true, false) or (true, false)", json!(null), &[json!(true), json!(true), json!(false)]);
        // The right side isn't run once the left settles it.
        gives("false and .a.b", json!({"a": 1}), &[json!(false)]);
        gives("true or .a.b", json!({"a": 1}), &[json!(true)]);
        fails("true and .a.b", json!({"a": 1}), ".name", Kind::Number);
        gives("not", json!(null), &[json!(true)]);
        gives("not", json!(0), &[json!(false)]);
    }

    #[test]
    fn equal_values_are_equal_however_they_are_written() {
        let pair = |left: Value, right: Value| json!({"a": left, "b": right});
        for (left, right) in [
            (json!(null), json!(null)),
            (json!(1), json!(1.0)),
            (json!(-1), json!(-1.0)),
            (json!("a"), json!("a")),
            (json!([1, [2, "x"]]), json!([1.0, [2, "x"]])),
            (json!({"x": 1, "y": {"z": null}}), json!({"y": {"z": null}, "x": 1})),
        ] {
            gives(".a == .b", pair(left.clone(), right.clone()), &[json!(true)]);
            gives(".a != .b", pair(left, right), &[json!(false)]);
        }
        for (left, right) in [
            (json!(null), json!(false)),
            (json!(0), json!(false)),
            (json!(1), json!("1")),
            (json!("a"), json!("A")),
            (json!("a"), json!("ab")),
            (json!([1, 2]), json!([2, 1])),
            (json!([1]), json!([1, 1])),
            (json!({"x": 1}), json!({"y": 1})),
            (json!({"x": 1}), json!({"x": 2})),
            (json!({"x": 1}), json!({"x": 1, "y": 1})),
            // One float, but two numbers.
            (json!(9_007_199_254_740_993_u64), json!(9_007_199_254_740_992_u64)),
            (json!(u64::MAX), json!(18_446_744_073_709_551_616.0)),
        ] {
            gives(".a == .b", pair(left.clone(), right.clone()), &[json!(false)]);
            gives(".a != .b", pair(left, right), &[json!(true)]);
        }
        // Each with each.
        gives("(1, 2) == (2, 3)", json!(null), &[json!(false), json!(true), json!(false), json!(false)]);
    }

    #[test]
    fn numbers_and_texts_have_an_order_and_nothing_else_does() {
        let order = |left: &str, right: &str, wanted: [bool; 4]| {
            for (sign, wanted) in ["<", "<=", ">", ">="].into_iter().zip(wanted) {
                gives(&format!("{left} {sign} {right}"), json!(null), &[json!(wanted)]);
            }
        };
        order("1", "2", [true, true, false, false]);
        order("2", "2.0", [false, true, false, true]);
        order("2.5", "2", [false, false, true, true]);
        order("9007199254740992", "9007199254740993", [true, true, false, false]);
        order(r#""a""#, r#""b""#, [true, true, false, false]);
        order(r#""é""#, r#""z""#, [false, false, true, true]);
        for (input, left, right) in [
            (json!(null), Kind::Null, Kind::Number),
            (json!("1"), Kind::Text, Kind::Number),
            (json!(true), Kind::Boolean, Kind::Number),
            (json!([]), Kind::List, Kind::Number),
            (json!({}), Kind::Object, Kind::Number),
        ] {
            assert_eq!(run(". < 1", &input, &mut Steps::for_request()), Err(Failure::NoOrder(left, right)));
        }
        assert_eq!(run(". >= .", &json!(null), &mut Steps::for_request()), Err(Failure::NoOrder(Kind::Null, Kind::Null)));
    }

    #[test]
    fn any_and_all_look_until_an_item_settles_it() {
        gives("any(. == 2)", json!([1, 2]), &[json!(true)]);
        gives("any(. == 3)", json!([1, 2]), &[json!(false)]);
        gives("any(.)", json!([]), &[json!(false)]);
        gives("all(. > 0)", json!([1, 2]), &[json!(true)]);
        gives("all(. > 1)", json!([1, 2]), &[json!(false)]);
        gives("all(.)", json!([]), &[json!(true)]);
        // The values of an object, as jq does.
        gives("any(. == 2)", json!({"a": 2}), &[json!(true)]);
        // Every value of an item's filter counts.
        gives("any(. == (1, 2))", json!([2]), &[json!(true)]);
        gives("all(. == (1, 2))", json!([2]), &[json!(false)]);
        // Items after the one that settles it aren't looked at.
        gives("any(.a == 1)", json!([{"a": 1}, 5]), &[json!(true)]);
        gives("all(.a == 1)", json!([{"a": 2}, 5]), &[json!(false)]);
        fails("any(.a == 1)", json!([5, {"a": 1}]), ".name", Kind::Number);
        fails("any(.)", json!(null), "any", Kind::Null);
        fails("all(.)", json!(null), "all", Kind::Null);
        fails("all(.)", json!("a"), "all", Kind::Text);
        fails("type | all(.)", json!("a"), "all", Kind::Text);
    }

    #[test]
    fn length_and_type_say_what_a_value_is() {
        for (value, kind, length) in [
            (json!(null), "null", Some(0)),
            (json!(true), "boolean", None),
            (json!(-5), "number", None),
            (json!("aé"), "string", Some(2)),
            (json!([1, 2, 3]), "array", Some(3)),
            (json!({"a": 1}), "object", Some(1)),
        ] {
            gives("type", value.clone(), &[json!(kind)]);
            match length {
                Some(length) => gives("length", value, &[json!(length)]),
                None => fails("length", value.clone(), "length", Kind::of(&value)),
            }
        }
    }

    #[test]
    fn the_text_functions_look_at_a_text() {
        gives(r#"startswith("ca")"#, json!("cargo"), &[json!(true)]);
        gives(r#"startswith("go")"#, json!("cargo"), &[json!(false)]);
        gives(r#"startswith("cargo test")"#, json!("cargo"), &[json!(false)]);
        gives(r#"endswith("go")"#, json!("cargo"), &[json!(true)]);
        gives(r#"endswith("ca")"#, json!("cargo"), &[json!(false)]);
        gives(r#"contains("arg")"#, json!("cargo"), &[json!(true)]);
        gives(r#"contains("Arg")"#, json!("cargo"), &[json!(false)]);
        gives(r#"contains("")"#, json!(""), &[json!(true)]);
        gives("ascii_downcase", json!("CarGO É"), &[json!("cargo É")]);
        gives(r#"ascii_downcase | contains("rm")"#, json!("RM -rf"), &[json!(true)]);
        for part in ["startswith", "endswith", "contains"] {
            for input in [json!(1), json!(true), json!(["a"]), json!({"a": "a"})] {
                let kind = Kind::of(&input);
                fails(&format!("{part}(\"a\")"), input, part, kind);
            }
        }
        fails("ascii_downcase", json!([]), "ascii_downcase", Kind::List);
    }

    /// The one difference from jq that isn't a failure: an edit has no
    /// command, and a rule about commands doesn't fail on it.
    #[test]
    fn null_in_a_text_function_is_false() {
        for part in ["startswith", "endswith", "contains"] {
            for text in ["rm", ""] {
                gives(&format!(".command | {part}(\"{text}\")"), json!({"command": null}), &[json!(false)]);
                gives(&format!(".command | {part}(\"{text}\")"), json!({}), &[json!(false)]);
            }
        }
        // Only those three: null has no text to change.
        fails(".command | ascii_downcase", json!({}), "ascii_downcase", Kind::Null);
    }

    #[test]
    fn only_true_is_true() {
        let input = json!([true, false, null, 1, "true", [true], {}]);
        let filter = Filter::read(".[]").expect("a filter");
        let mut steps = Steps::for_request();
        let is_true: Vec<bool> = filter.run(&input, &mut steps).expect("its items").iter().map(Output::is_true).collect();
        assert_eq!(is_true, [true, false, false, false, false, false, false]);
    }

    #[test]
    fn each_part_each_item_and_each_piece_of_a_text_is_a_step() {
        let input = json!({"list": vec![0; 100], "text": "a".repeat(640), "same": "a".repeat(640)});
        // The path and its input, the step, and its name.
        let list = steps_of(".list", &input);
        assert_eq!(list, 4);
        assert_eq!(steps_of(".list[]", &input), list + 101);
        // Each item is a step, and so are the three parts and the comparison.
        assert_eq!(steps_of(".list | any(. == 1)", &input), list + 2 + 100 * 5);
        assert_eq!(steps_of(".text | length", &input), steps_of(".text", &input) + 2 + 10);
        assert_eq!(steps_of(r#".text | contains("b")"#, &input), steps_of(".text", &input) + 2 + 11);
        // Only as much as the start needs.
        assert_eq!(steps_of(r#".text | startswith("b")"#, &input), steps_of(".text", &input) + 2 + 1);
        assert_eq!(steps_of(".text == .same", &input), 2 * steps_of(".text", &input) + 1 + 1 + 10);
        // A text that a filter made is copied, and that is paid for too.
        assert_eq!(steps_of("ascii_downcase | ., .", &json!("a".repeat(640))), 5 + 3 * 10);
    }

    #[test]
    fn a_filter_out_of_steps_fails_and_no_later_one_runs() {
        let input = json!(["a", "a"]);
        let filter = r#"any(contains("b"))"#;
        let needed = steps_of(filter, &input);
        assert_eq!(run(filter, &input, &mut Steps { left: needed }), Ok(vec![json!(false)]));
        for left in 0..needed {
            let mut steps = Steps { left };
            assert_eq!(run(filter, &input, &mut steps), Err(Failure::OutOfSteps), "{left} steps");
            assert_eq!(steps.left(), 0);
            assert_eq!(run("true", &input, &mut steps), Err(Failure::OutOfSteps));
        }
    }

    /// The largest request that is read whole, 64 KiB of text, with a list of
    /// 5,000 in it.
    fn large() -> Value {
        let items: Vec<Value> = (0..5000).map(|item| json!(item)).collect();
        json!({"kind": "execute", "command": "a".repeat(64 * 1024), "paths": [], "rawInput": {"items": items}})
    }

    /// 512 rules, both lists full, as people write them.
    #[test]
    fn two_full_lists_of_rules_fit_in_one_requests_steps() {
        let input = large();
        let mut steps = Steps::for_request();
        for rule in 0..512 {
            let filter = match rule % 4 {
                0 => format!(r#".kind == "execute" and (.command | startswith("cargo test {rule}"))"#),
                1 => format!(r#".command == "cargo test {rule}""#),
                2 => format!(r#".kind == "edit" and (.paths | all(. == "/w/{rule}"))"#),
                _ => format!(r#".mcp.server == "github" and .mcp.tool == "tool {rule}""#),
            };
            assert_eq!(run(&filter, &input, &mut steps), Ok(vec![json!(false)]), "{filter}");
        }
        assert!(steps.left() > REQUEST / 2, "{} steps left", steps.left());
    }

    /// 512 rules that each look at all of it take one request's steps
    /// together, not each.
    #[test]
    fn rules_that_look_at_everything_share_one_requests_steps() {
        let input = large();
        for filter in [r#".command | contains("rm")"#, ".rawInput.items | any(. == \"rm\")", ". == ."] {
            let (mut steps, mut answered) = (Steps::for_request(), 0);
            for _ in 0..512 {
                let before = steps.left();
                match run(filter, &input, &mut steps) {
                    Ok(_) => answered += 1,
                    Err(failure) => assert_eq!((failure, steps.left()), (Failure::OutOfSteps, 0), "{filter}"),
                }
                assert!(steps.left() <= before);
            }
            assert!((1..512).contains(&answered), "{filter}: {answered} answered");
            assert_eq!(steps.left(), 0, "{filter}");
        }
    }

    #[test]
    fn a_failure_says_what_went_wrong() {
        let failure = |filter, input| run(filter, &input, &mut Steps::for_request()).map_err(|failure| failure.to_string());
        assert_eq!(failure(".a", json!([])), Err("`.name` can't be used on a list".into()));
        assert_eq!(failure(". < 1", json!(null)), Err("null and a number can't be put in order".into()));
        assert_eq!(Failure::OutOfSteps.to_string(), "the rules took too many steps for one request");
    }
}
