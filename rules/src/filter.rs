//! A filter as a closed type: only what a rule can use has a form here, so
//! one that was read can't hold anything else (types R1, R11).

use serde_json::Value;

/// A rule's filter, which only [`Filter::read`] makes.
#[derive(Clone, Debug, PartialEq)]
pub struct Filter(pub(crate) Node);

/// One part of a filter. How deep they nest is bounded when it is read
/// (`read::NESTING` and `read::OPERATORS`), and running relies on it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Node {
    /// `.`
    Input,
    /// `null`, `true`, `false`, a number, or a text; never a list or an
    /// object.
    Literal(Value),
    /// `.a[0][]`: a path from what a filter gives.
    At(Box<Node>, Vec<Step>),
    /// Two filters and what joins them.
    Join(Box<Node>, Join, Box<Node>),
    /// Two filters whose values are compared, each with each.
    Compare(Box<Node>, Comparison, Box<Node>),
    /// A function of the input.
    Call(Function),
}

/// One step of a path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// `.a`, `."a"`, or `.["a"]`
    Key(String),
    /// `.[0]`
    Index(u32),
    /// `.[]`
    Each,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Join {
    /// `|`
    Pipe,
    /// `,`
    Comma,
    /// `//`
    Alternative,
    And,
    Or,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Comparison {
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Function {
    Not,
    Type,
    Length,
    Downcase,
    Any(Box<Node>),
    All(Box<Node>),
    StartsWith(String),
    EndsWith(String),
    Contains(String),
    /// The words that the request's command starts with, at least one.
    Runs(Vec<String>),
    /// The word to find in the request's command, as `command::one_word` gives
    /// it.
    Mentions(String),
    /// Whether the request's paths are in the directory that this gives for
    /// the request. Links aren't followed (`path`).
    Inside(Box<Node>),
}
