//! A text read as a filter: bounds before anything that recurses, jaq's
//! lexer, the words and signs a rule can use, jaq's parser, and the walk that
//! makes our own closed type (OpenSpec change `agents-permission-rules`,
//! decision 1).

use jaq_core::load::lex::{self, StrPart, Tok, Token};
use jaq_core::load::parse::{self, BinaryOp, Term};
use jaq_core::load::{Lexer, Parser};
use jaq_core::ops::Cmp;
use jaq_core::path::{Opt, Part, Path};
use serde_json::{Number, Value};

use crate::command;
use crate::filter::{Comparison, Filter, Function, Join, Node, Step};
use crate::refusal::{Refusal, Why};

/// The most bytes a filter has (proposal decision 8).
const LENGTH: usize = 4096;

/// The most brackets, `|`, `and`, and `or` a filter has in all. jaq's lexer,
/// its parser, our walk, and the evaluator call themselves for each bracket,
/// and the parser for each `|` too, on stacks of which the smallest is 1 MiB
/// (the main thread on Windows).
const NESTING: usize = 32;

/// The most `,`, `//`, and comparisons a filter has in all. They don't nest in
/// the text, but each puts what is before it one level deeper in the tree.
/// With [`NESTING`], this bounds the tree's depth.
const OPERATORS: usize = 128;

/// A reason and the byte of the text it is about.
type Refused = (usize, Why);

impl Filter {
    /// The filter that `text` writes, or why a rule can't have it.
    pub fn read(text: &str) -> Result<Filter, Refusal> {
        read(text).map(Filter).map_err(|(offset, why)| Refusal::new(text, offset, why))
    }
}

fn read(text: &str) -> Result<Node, Refused> {
    bounded(text)?;
    let tokens = Lexer::new(text).lex().map_err(|errors| not_lexed(text, &errors))?;
    Words { text, nested: 0, operators: 0 }.all_usable(&tokens)?;
    let term = Parser::new(&tokens).parse(|parser| parser.term()).map_err(|errors| not_parsed(text, &errors))?;
    Walk { text }.node(&term)
}

/// Refuses what jaq's lexer may not be given: it calls itself for each
/// bracket, also in a `\(` in a text. A comment is refused too: jaq's has
/// rules of its own for where it ends, and a quote in one, read differently
/// here, would hide brackets from the count.
fn bounded(text: &str) -> Result<(), Refused> {
    if text.len() > LENGTH {
        let at = text.char_indices().map(|(at, _)| at).take_while(|at| *at <= LENGTH).last();
        return Err((at.unwrap_or(0), Why::TooLong));
    }
    let mut opened = 0;
    let mut quoted = false;
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        match (quoted, c) {
            (_, '"') => quoted = !quoted,
            (true, '\\') => {
                if chars.next().is_some_and(|(_, escaped)| escaped == '(') {
                    return Err((at, Why::not_for_rules("\\(")));
                }
            }
            (false, '#') => return Err((at, Why::not_for_rules("#"))),
            (false, '(' | '[' | '{') => {
                opened += 1;
                if opened > NESTING {
                    return Err((at, Why::TooNested));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Where in `text` its slice `part` starts.
fn offset(text: &str, part: &str) -> usize {
    (part.as_ptr() as usize).saturating_sub(text.as_ptr() as usize).min(text.len())
}

fn not_lexed(text: &str, errors: &[lex::Error<&str>]) -> Refused {
    let Some((expected, rest)) = errors.first() else {
        return (0, Why::Expected("a filter".into()));
    };
    let at = offset(text, rest);
    let next = rest.chars().next();
    #[allow(clippy::wildcard_enum_match_arm, reason = "foreign enum: jaq_core::load::lex::Expect, non-exhaustive")]
    let why = match expected {
        // The lexer stopped inside a bracket, at the end, at another bracket's
        // close, or at a character that it doesn't know.
        lex::Expect::Delim(open) => match next {
            Some(c) if !matches!(c, ')' | ']' | '}') => Why::not_for_rules(&c.to_string()),
            _ => return (offset(text, open), Why::NeverClosed(open.chars().next().unwrap_or('('))),
        },
        lex::Expect::Digit => Why::Expected("a digit".into()),
        lex::Expect::Ident => Why::Expected("a name".into()),
        lex::Expect::Escape => Why::Expected("an escape such as `\\n` or `\\\\`".into()),
        // jaq reads no character that is written as two halves.
        lex::Expect::Unicode if rest.bytes().take(4).filter(u8::is_ascii_hexdigit).count() == 4 => {
            Why::Expected("a whole character after `\\u`: write it as itself".into())
        }
        lex::Expect::Unicode => Why::Expected("four hexadecimal digits of a character".into()),
        _ => match next {
            Some(c @ (')' | ']' | '}')) => Why::Expected(format!("an opening bracket before `{c}`")),
            Some(c) => Why::not_for_rules(&c.to_string()),
            None => Why::Expected("more".into()),
        },
    };
    (at, why)
}

fn not_parsed(text: &str, errors: &[parse::TError<'_, &str>]) -> Refused {
    let Some((expected, found)) = errors.first() else {
        return (0, Why::Expected("a filter".into()));
    };
    let at = found.map_or(text.len(), |token| offset(text, token.as_str()));
    #[allow(clippy::wildcard_enum_match_arm, reason = "foreign enum: jaq_core::load::parse::Expect, non-exhaustive")]
    let what = match expected {
        parse::Expect::Just(sign) => format!("`{sign}`"),
        parse::Expect::Term => "a value".into(),
        parse::Expect::Key => "a name".into(),
        parse::Expect::SemicolonOrRParen => "`)`".into(),
        parse::Expect::Nothing => "`|`, `and`, `or`, or the end".into(),
        other => other.as_str().to_string(),
    };
    (at, Why::Expected(what))
}

/// The words a filter can have outside its texts and after no `.`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Word {
    And,
    Or,
    Null,
    True,
    False,
    Not,
    Type,
    Length,
    Downcase,
    Any,
    All,
    StartsWith,
    EndsWith,
    Contains,
    Runs,
    Mentions,
    Inside,
}

impl Word {
    fn of(name: &str) -> Option<Word> {
        Some(match name {
            "and" => Word::And,
            "or" => Word::Or,
            "null" => Word::Null,
            "true" => Word::True,
            "false" => Word::False,
            "not" => Word::Not,
            "type" => Word::Type,
            "length" => Word::Length,
            "ascii_downcase" => Word::Downcase,
            "any" => Word::Any,
            "all" => Word::All,
            "startswith" => Word::StartsWith,
            "endswith" => Word::EndsWith,
            "contains" => Word::Contains,
            "runs" => Word::Runs,
            "mentions" => Word::Mentions,
            "inside" => Word::Inside,
            _ => return None,
        })
    }
}

/// The pass over the tokens, before the parser: only what a rule can use goes
/// on to it, and no more of that than it can take. Here a refusal knows its
/// place, which the parsed tree doesn't keep for signs and brackets.
struct Words<'s> {
    text: &'s str,
    nested: usize,
    operators: usize,
}

impl Words<'_> {
    /// `tokens` are the whole text's or a bracket's, its closing one last.
    fn all_usable(&mut self, tokens: &[Token<&str>]) -> Result<(), Refused> {
        // Whether a value starts here. A `[` would then make a list; after a
        // value it takes a part of it.
        let mut starts = true;
        for Token(word, kind) in tokens {
            let refused = |why| Err((offset(self.text, word), why));
            starts = match kind {
                Tok::Str(_) | Tok::Num => false,
                Tok::Word => match Word::of(word) {
                    Some(Word::And | Word::Or) => {
                        self.nest(word)?;
                        true
                    }
                    Some(_) => false,
                    None => return refused(Why::not_for_rules(word)),
                },
                Tok::Var | Tok::Fmt => return refused(Why::not_for_rules(word)),
                Tok::Sym => match *word {
                    "|" => {
                        self.nest(word)?;
                        true
                    }
                    "," | "//" | "==" | "!=" | "<" | "<=" | ">" | ">=" => {
                        self.operators += 1;
                        if self.operators > OPERATORS {
                            return refused(Why::TooManyOperators);
                        }
                        true
                    }
                    ")" | "]" => false,
                    // `.` and `.name`
                    sign if sign.starts_with('.') && sign != ".." => false,
                    sign => return refused(Why::not_for_rules(sign)),
                },
                Tok::Block(inner) => {
                    let list = starts && word.starts_with('[');
                    if list || word.starts_with('{') {
                        return refused(Why::not_for_rules(&word[..1]));
                    }
                    self.nest(word)?;
                    if word.starts_with('[') {
                        self.one_place(word, inner)?;
                    } else {
                        self.all_usable(inner)?;
                    }
                    false
                }
            };
        }
        Ok(())
    }

    fn nest(&mut self, word: &str) -> Result<(), Refused> {
        self.nested += 1;
        if self.nested > NESTING {
            return Err((offset(self.text, word), Why::TooNested));
        }
        Ok(())
    }

    /// A path's `[ ]` holds nothing, a number from 0, or a text: `inner` ends
    /// with the closing bracket.
    fn one_place(&self, block: &str, inner: &[Token<&str>]) -> Result<(), Refused> {
        match inner {
            [_] | [Token(_, Tok::Str(_)), _] => Ok(()),
            [Token(number, Tok::Num), _] if number.parse::<u32>().is_ok() => Ok(()),
            _ => {
                let at = inner.first().map_or(block, Token::as_str);
                Err((offset(self.text, at), Why::NotAPlace))
            }
        }
    }
}

/// The walk of jaq's tree. It takes only the forms it names, whatever the
/// pass before the parser let through.
struct Walk<'s> {
    text: &'s str,
}

impl Walk<'_> {
    fn refused<T>(&self, word: &str, why: Why) -> Result<T, Refused> {
        Err((offset(self.text, word), why))
    }

    /// A form that [`Words`] refuses by its sign, so its place isn't known
    /// here.
    fn unknown<T>(&self, form: &str) -> Result<T, Refused> {
        Err((0, Why::not_for_rules(form)))
    }

    fn boxed(&self, term: &Term<&str>) -> Result<Box<Node>, Refused> {
        self.node(term).map(Box::new)
    }

    fn node(&self, term: &Term<&str>) -> Result<Node, Refused> {
        match term {
            Term::Id => Ok(Node::Input),
            Term::Num(digits) => match number(digits) {
                Some(number) => Ok(Node::Literal(Value::Number(number))),
                None => self.refused(digits, Why::NotANumber),
            },
            Term::Str(None, parts) => self.quoted(parts).map(|text| Node::Literal(Value::String(text))),
            Term::BinOp(left, operator, right) => self.joined(left, operator, right),
            Term::Path(from, Path(parts)) => {
                let steps = parts.iter().map(|(part, optional)| self.step(part, optional));
                Ok(Node::At(self.boxed(from)?, steps.collect::<Result<_, _>>()?))
            }
            Term::Call(name, arguments) => self.call(name, arguments),
            Term::Recurse => self.unknown(".."),
            Term::Str(Some(format), _) => self.refused(format, Why::not_for_rules(format)),
            Term::Arr(_) => self.unknown("["),
            Term::Obj(_) => self.unknown("{"),
            Term::Neg(_) => self.unknown("-"),
            Term::Label(name, _) | Term::Break(name) | Term::Var(name) => self.refused(name, Why::not_for_rules(name)),
            Term::Fold(word, ..) => self.refused(word, Why::not_for_rules(word)),
            Term::TryCatch(..) => self.unknown("?"),
            Term::IfThenElse(..) => self.unknown("if"),
            Term::Def(..) => self.unknown("def"),
        }
    }

    fn joined(&self, left: &Term<&str>, operator: &BinaryOp<&str>, right: &Term<&str>) -> Result<Node, Refused> {
        let join = |join| Ok(Node::Join(self.boxed(left)?, join, self.boxed(right)?));
        match operator {
            BinaryOp::Pipe(None) => join(Join::Pipe),
            BinaryOp::Comma => join(Join::Comma),
            BinaryOp::Alt => join(Join::Alternative),
            BinaryOp::And => join(Join::And),
            BinaryOp::Or => join(Join::Or),
            BinaryOp::Cmp(comparison) => {
                let comparison = match comparison {
                    Cmp::Eq => Comparison::Equal,
                    Cmp::Ne => Comparison::NotEqual,
                    Cmp::Lt => Comparison::Less,
                    Cmp::Le => Comparison::LessOrEqual,
                    Cmp::Gt => Comparison::Greater,
                    Cmp::Ge => Comparison::GreaterOrEqual,
                };
                Ok(Node::Compare(self.boxed(left)?, comparison, self.boxed(right)?))
            }
            BinaryOp::Pipe(Some(_)) => self.unknown("as"),
            BinaryOp::Math(_) => self.unknown("+"),
            BinaryOp::Assign | BinaryOp::Update | BinaryOp::UpdateMath(_) | BinaryOp::UpdateAlt => self.unknown("="),
        }
    }

    fn step(&self, part: &Part<Term<&str>>, optional: &Opt) -> Result<Step, Refused> {
        match (part, optional) {
            (_, Opt::Optional) => self.unknown("?"),
            (Part::Range(None, None), Opt::Essential) => Ok(Step::Each),
            (Part::Index(Term::Str(None, parts)), Opt::Essential) => self.quoted(parts).map(Step::Key),
            (Part::Index(Term::Num(digits)), Opt::Essential) => match digits.parse() {
                Ok(index) => Ok(Step::Index(index)),
                Err(_) => self.refused(digits, Why::NotAPlace),
            },
            (Part::Index(_) | Part::Range(..), Opt::Essential) => self.unknown("["),
        }
    }

    fn call(&self, name: &str, arguments: &[Term<&str>]) -> Result<Node, Refused> {
        let Some(word) = Word::of(name) else {
            return self.refused(name, Why::not_for_rules(name));
        };
        let alone = |node| match arguments {
            [] => Ok(node),
            _ => self.refused(name, Why::TakesNothing(name.into())),
        };
        let filter = || match arguments {
            [filter] => self.boxed(filter),
            _ => self.refused(name, Why::TakesAFilter(name.into())),
        };
        let text = || match arguments {
            [Term::Str(None, parts)] => self.quoted(parts),
            _ => self.refused(name, Why::TakesAText(name.into())),
        };
        match word {
            Word::And | Word::Or => self.refused(name, Why::Expected(format!("a value before `{name}`"))),
            Word::Null => alone(Node::Literal(Value::Null)),
            Word::True => alone(Node::Literal(Value::Bool(true))),
            Word::False => alone(Node::Literal(Value::Bool(false))),
            Word::Not => alone(Node::Call(Function::Not)),
            Word::Type => alone(Node::Call(Function::Type)),
            Word::Length => alone(Node::Call(Function::Length)),
            Word::Downcase => alone(Node::Call(Function::Downcase)),
            Word::Any => Ok(Node::Call(Function::Any(filter()?))),
            Word::All => Ok(Node::Call(Function::All(filter()?))),
            Word::Inside => Ok(Node::Call(Function::Inside(filter()?))),
            Word::StartsWith => Ok(Node::Call(Function::StartsWith(text()?))),
            Word::EndsWith => Ok(Node::Call(Function::EndsWith(text()?))),
            Word::Contains => Ok(Node::Call(Function::Contains(text()?))),
            Word::Runs => match command::first_words(&text()?) {
                Some(words) => Ok(Node::Call(Function::Runs(words))),
                None => self.refused(name, Why::TakesACommand),
            },
            Word::Mentions => match command::one_word(&text()?) {
                Some(word) => Ok(Node::Call(Function::Mentions(word))),
                None => self.refused(name, Why::TakesAWord),
            },
        }
    }

    /// The text that `parts` of a quoted one make.
    fn quoted(&self, parts: &[StrPart<&str, Term<&str>>]) -> Result<String, Refused> {
        let mut text = String::new();
        for part in parts {
            match part {
                StrPart::Str(part) => text.push_str(part),
                StrPart::Char(c) => text.push(*c),
                StrPart::Term(_) => return self.unknown("\\("),
            }
        }
        Ok(text)
    }
}

/// The number that `digits` write, held exactly when it is a whole one of 64
/// bits. `None` for one that no float reaches.
fn number(digits: &str) -> Option<Number> {
    match digits.parse::<u64>() {
        Ok(whole) => Some(whole.into()),
        Err(_) => Number::from_f64(digits.parse().ok()?),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `docs/permission-rules.md` names every word and operator that a filter
    /// can use (`agents-permission-rules` 8.1b).
    #[test]
    fn the_reference_names_every_word_and_operator() {
        let reference = include_str!("../../docs/permission-rules.md");
        // The words are the arms of `Word::of`.
        let source = include_str!("read.rs");
        let of = &source[source.find("fn of(name: &str)").expect("Word::of")..];
        let arms = &of[..of.find("_ => return None").expect("its end")];
        let words: Vec<&str> = arms.lines().filter_map(|line| line.trim().strip_prefix('"')?.split_once('"').map(|arm| arm.0)).collect();
        assert!(words.len() >= 17 && words.iter().all(|word| Word::of(word).is_some()), "{words:?}");
        for word in words {
            let written = [format!("`{word}`"), format!("`{word}("), format!(" {word} b`"), format!("\\| {word}`")];
            assert!(written.iter().any(|written| reference.contains(written)), "{word}");
        }
        for operator in [".a", ".[0]", ".[]", "a \\| b", "a, b", "a // b", "==", "!=", "<", "<=", ">", ">=", "( … )"] {
            assert!(reference.contains(&format!("`{operator}`")), "{operator}");
        }
    }

    fn text(node: &str) -> Node {
        Node::Literal(json!(node))
    }

    fn at(names: &[&str]) -> Node {
        let steps = names.iter().map(|name| Step::Key((*name).into())).collect();
        Node::At(Box::new(Node::Input), steps)
    }

    fn join(left: Node, join: Join, right: Node) -> Node {
        Node::Join(Box::new(left), join, Box::new(right))
    }

    fn compare(left: Node, comparison: Comparison, right: Node) -> Node {
        Node::Compare(Box::new(left), comparison, Box::new(right))
    }

    #[track_caller]
    fn is(filter: &str, node: Node) {
        assert_eq!(Filter::read(filter), Ok(Filter(node)), "{filter}");
    }

    #[track_caller]
    fn refused(filter: &str, place: usize, why: Why) {
        assert_eq!(Filter::read(filter), Err(Refusal { place, why }), "{filter}");
    }

    fn not_for_rules(word: &str) -> Why {
        Why::NotForRules(word.into())
    }

    #[test]
    fn literals_are_read() {
        is("null", Node::Literal(Value::Null));
        is("true", Node::Literal(json!(true)));
        is("false", Node::Literal(json!(false)));
        is("0", Node::Literal(json!(0)));
        is("18446744073709551615", Node::Literal(json!(u64::MAX)));
        is("1.5e2", Node::Literal(json!(150.0)));
        is(r#""cargo test""#, text("cargo test"));
        is(r#""""#, text(""));
        is(r#""a\"b\\c\/\n\té""#, text("a\"b\\c/\n\té"));
        // Signs in a text are only a text, however many.
        let signs = "([{|#-,".repeat(100);
        is(&format!("\"{signs}\""), text(&signs));
    }

    #[test]
    fn paths_are_read() {
        is(".", Node::Input);
        is(".command", at(&["command"]));
        is(".mcp.server", at(&["mcp", "server"]));
        is(r#"."a b".c"#, at(&["a b", "c"]));
        is(r#".["a b"]"#, at(&["a b"]));
        // After a `.`, a word of jq's is a name.
        is(".end.def", at(&["end", "def"]));
        is(
            ".paths[0].a[]",
            Node::At(
                Box::new(Node::Input),
                vec![Step::Key("paths".into()), Step::Index(0), Step::Key("a".into()), Step::Each],
            ),
        );
        is(".[]", Node::At(Box::new(Node::Input), vec![Step::Each]));
        is(".[4294967295]", Node::At(Box::new(Node::Input), vec![Step::Index(u32::MAX)]));
        is("(.a).b", Node::At(Box::new(at(&["a"])), vec![Step::Key("b".into())]));
    }

    #[test]
    fn joins_and_comparisons_are_read_with_jqs_order() {
        is(".a | .b", join(at(&["a"]), Join::Pipe, at(&["b"])));
        is(".a, .b", join(at(&["a"]), Join::Comma, at(&["b"])));
        is(".a // .b", join(at(&["a"]), Join::Alternative, at(&["b"])));
        is(".a and .b", join(at(&["a"]), Join::And, at(&["b"])));
        is(".a or .b", join(at(&["a"]), Join::Or, at(&["b"])));
        for (sign, comparison) in [
            ("==", Comparison::Equal),
            ("!=", Comparison::NotEqual),
            ("<", Comparison::Less),
            ("<=", Comparison::LessOrEqual),
            (">", Comparison::Greater),
            (">=", Comparison::GreaterOrEqual),
        ] {
            is(&format!(".a {sign} 1"), compare(at(&["a"]), comparison, Node::Literal(json!(1))));
        }
        // `==` before `and`, `and` before `or`, `or` before `|`.
        is(
            r#".a == "x" and .b or .c | not"#,
            join(
                join(
                    join(compare(at(&["a"]), Comparison::Equal, text("x")), Join::And, at(&["b"])),
                    Join::Or,
                    at(&["c"]),
                ),
                Join::Pipe,
                Node::Call(Function::Not),
            ),
        );
        is(
            ".a and (.b or .c)",
            join(at(&["a"]), Join::And, join(at(&["b"]), Join::Or, at(&["c"]))),
        );
    }

    #[test]
    fn functions_are_read() {
        is("not", Node::Call(Function::Not));
        is("type", Node::Call(Function::Type));
        is("length", Node::Call(Function::Length));
        is("ascii_downcase", Node::Call(Function::Downcase));
        is("any(.a)", Node::Call(Function::Any(Box::new(at(&["a"])))));
        is("all(.)", Node::Call(Function::All(Box::new(Node::Input))));
        is("inside(.cwd)", Node::Call(Function::Inside(Box::new(at(&["cwd"])))));
        is(r#"startswith("a")"#, Node::Call(Function::StartsWith("a".into())));
        is(r#"endswith("a")"#, Node::Call(Function::EndsWith("a".into())));
        is(r#"contains("a")"#, Node::Call(Function::Contains("a".into())));
        is(r#"runs("cargo test")"#, Node::Call(Function::Runs(vec!["cargo".into(), "test".into()])));
        is(r#"runs(" git  -C 'a b' ")"#, Node::Call(Function::Runs(vec!["git".into(), "-C".into(), "a b".into()])));
        is(r#"mentions("RM")"#, Node::Call(Function::Mentions("rm".into())));
    }

    /// A rule that could never match, or that looks for more than one word
    /// by its spaces, says so when it is written.
    #[test]
    fn runs_and_mentions_say_what_they_can_look_for() {
        for text in ["", " ", "a; b", "cargo test && ls", "cargo test 2>&1", "'cargo' test", "ls *", "ls é", "$a", "ls\\n"] {
            refused(&format!("runs(\"{text}\")"), 1, Why::TakesACommand);
        }
        for text in ["", " ", "rm -rf", "rm ", "a\\tb", "a\\nb", "\\u0000"] {
            refused(&format!("mentions(\"{text}\")"), 1, Why::TakesAWord);
        }
    }

    #[test]
    fn a_function_is_told_what_it_takes() {
        for word in ["startswith", "endswith", "contains", "runs", "mentions"] {
            for arguments in ["", "(.a)", "(1)", r#"("a", "b")"#] {
                refused(&format!("{word}{arguments}"), 1, Why::TakesAText(word.into()));
            }
        }
        for word in ["any", "all", "inside"] {
            refused(&format!(".a | {word}"), 6, Why::TakesAFilter(word.into()));
        }
        for word in ["null", "true", "false", "not", "type", "length", "ascii_downcase"] {
            refused(&format!("{word}(.a)"), 1, Why::TakesNothing(word.into()));
        }
        refused(r#"startswith("a"; "b")"#, 15, not_for_rules(";"));
    }

    /// Every part of jq that the design leaves out, by the word or the sign
    /// that says it.
    #[test]
    fn a_part_of_jq_that_rules_do_not_have_is_named_with_its_place() {
        for (filter, place, word) in [
            ("def f: f; f", 1, "def"),
            (". as $x | $x", 3, "as"),
            ("$x", 1, "$x"),
            ("$ENV", 1, "$ENV"),
            ("reduce .[] as $x (0; . + $x)", 1, "reduce"),
            ("foreach .[] as $x (0; . + $x)", 1, "foreach"),
            ("range(9)", 1, "range"),
            ("..", 1, ".."),
            ("recurse", 1, "recurse"),
            ("1 + 1", 3, "+"),
            ("1 - 1", 3, "-"),
            ("-1", 1, "-"),
            ("2 * 2", 3, "*"),
            ("2 / 2", 3, "/"),
            ("2 % 2", 3, "%"),
            ("{}", 1, "{"),
            ("{a: 1}", 1, "{"),
            ("[]", 1, "["),
            (".a | [.b]", 6, "["),
            (".a == [1]", 7, "["),
            (".a = 1", 4, "="),
            (".a |= 1", 4, "|="),
            (".a += 1", 4, "+="),
            (".a //= 1", 4, "//="),
            ("try .a", 1, "try"),
            (".a?", 3, "?"),
            (".a[]?", 5, "?"),
            ("if .a then .b else .c end", 1, "if"),
            ("label $out | .a", 1, "label"),
            ("break $out", 1, "break"),
            (r#".command | test("cargo")"#, 12, "test"),
            ("env", 1, "env"),
            ("input", 1, "input"),
            ("inputs", 1, "inputs"),
            ("now", 1, "now"),
            ("debug", 1, "debug"),
            ("halt", 1, "halt"),
            ("halt_error", 1, "halt_error"),
            (r#"import "a" as a; a"#, 1, "import"),
            (r#"include "a"; a"#, 1, "include"),
            ("a::b", 1, "a::b"),
            ("@base64", 1, "@base64"),
            (r#"@json "a""#, 1, "@json"),
            (r#""a\(1)""#, 3, "\\("),
            (r#"."a\(1)""#, 4, "\\("),
            ("empty", 1, "empty"),
            ("error", 1, "error"),
            ("select(.a)", 1, "select"),
            ("ascii_upcase", 1, "ascii_upcase"),
            (".a # why", 4, "#"),
            (".a & .b", 4, "&"),
            (".a == 'x'", 7, "'"),
            ("(.a & .b)", 5, "&"),
        ] {
            refused(filter, place, not_for_rules(word));
        }
    }

    #[test]
    fn a_path_takes_one_place() {
        for (filter, place) in [
            (".[1:2]", 3),
            (".[:2]", 3),
            (".[-1]", 3),
            (".[1.5]", 3),
            (".[4294967296]", 3),
            (".[.a]", 3),
            (".a[0, 1]", 4),
            (r#".["a" | "b"]"#, 3),
        ] {
            refused(filter, place, Why::NotAPlace);
        }
    }

    #[test]
    fn what_is_missing_is_named_with_its_place() {
        let expected = |what: &str| Why::Expected(what.into());
        refused("", 1, expected("a value"));
        refused("  ", 3, expected("a value"));
        refused(".a and", 7, expected("a value"));
        refused("()", 2, expected("a value"));
        refused("and .a", 1, expected("a value before `and`"));
        refused(".a 1", 4, expected("`|`, `and`, `or`, or the end"));
        refused(". a", 3, not_for_rules("a"));
        refused("any(.a", 4, Why::NeverClosed('('));
        refused(".a[0", 3, Why::NeverClosed('['));
        refused(".a[0)", 3, Why::NeverClosed('['));
        refused(r#".a == "x"#, 7, Why::NeverClosed('"'));
        refused(".a)", 3, expected("an opening bracket before `)`"));
        refused("1.", 3, expected("a digit"));
        refused("$", 2, expected("a name"));
        refused(r#""\x""#, 3, expected("an escape such as `\\n` or `\\\\`"));
        refused(r#""\u12""#, 6, expected("four hexadecimal digits of a character"));
        for halves in [r#""\ud800""#, r#""\ud83d\ude00""#] {
            refused(halves, 4, expected("a whole character after `\\u`: write it as itself"));
        }
        is("\"😀\"", text("😀"));
        refused("1e999", 1, Why::NotANumber);
    }

    #[test]
    fn a_filter_is_read_up_to_each_bound_and_no_further() {
        let quoted = |length: usize| format!("\"{}\"", "a".repeat(length - 2));
        assert!(Filter::read(&quoted(LENGTH)).is_ok());
        refused(&quoted(LENGTH + 1), LENGTH + 1, Why::TooLong);
        // The bytes are bounded, and the place is in characters.
        refused(&"é".repeat(LENGTH), LENGTH / 2 + 1, Why::TooLong);

        let brackets = |count: usize| format!("{}.{}", "(".repeat(count), ")".repeat(count));
        assert!(Filter::read(&brackets(NESTING)).is_ok());
        refused(&brackets(NESTING + 1), NESTING + 1, Why::TooNested);
        for joint in ["|", " and ", " or "] {
            assert!(Filter::read(&format!(".{}", format!("{joint}.").repeat(NESTING))).is_ok());
            let more = Filter::read(&format!(".{}", format!("{joint}.").repeat(NESTING + 1)));
            assert_eq!(more.map_err(|refusal| refusal.why), Err(Why::TooNested), "{joint}");
        }
        // They are counted together.
        let mixed = format!("{}{}", brackets(NESTING / 2), " | .[0]".repeat(NESTING / 4));
        assert!(Filter::read(&mixed).is_ok());
        let more = Filter::read(&format!("{mixed} or ."));
        assert_eq!(more.map_err(|refusal| refusal.why), Err(Why::TooNested));

        for joint in [",", "//", "=="] {
            assert!(Filter::read(&format!(".{}", format!("{joint}.").repeat(OPERATORS))).is_ok());
            let more = Filter::read(&format!(".{}", format!("{joint}.").repeat(OPERATORS + 1)));
            assert_eq!(more.map_err(|refusal| refusal.why), Err(Why::TooManyOperators), "{joint}");
        }
    }

    /// The bounds themselves, on which the size of a stack rests
    /// (`tests/small_stack.rs`).
    #[test]
    fn the_bounds_are_what_the_design_says() {
        assert_eq!((LENGTH, NESTING, OPERATORS), (4096, 32, 128));
    }

    /// A quote that the bounds and jaq's lexer read differently would hide
    /// brackets from the count.
    #[test]
    fn brackets_after_any_quote_are_counted() {
        let many = "(".repeat(NESTING + 1);
        for before in [r#""a""#, r#""\"""#, r#""\\""#, r#""\\\"""#, r#""\u0022""#, r#""\u""#, r#""\x""#, "'", "\"\n\""] {
            let read = Filter::read(&format!("{before}{many}"));
            assert_eq!(read.map_err(|refusal| refusal.why), Err(Why::TooNested), "{before}");
        }
        refused(&format!("# \"\n{many}"), 1, not_for_rules("#"));
    }
}
