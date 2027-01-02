//! Permission rules for agent zones (OpenSpec change
//! `agents-permission-rules`): what a rule's filter says, and what it gives
//! for a request. Brindle checks the config and tries a rule with it, and the
//! terminal server decides with it, so both read a rule in one way. Pure as a
//! crate (fcis R4).
//!
//! A filter is written in jq's syntax and holds a small part of it
//! (decision 1). jaq's interpreter isn't used: a filter of 13 characters
//! overflows its stack, which ends the whole server, and nothing in the
//! process can stop it. So:
//!
//! - **Reading** ([`Filter::read`]) bounds the text before jaq's lexer and
//!   parser see it, since both recurse. What they give becomes a closed type
//!   of ours, or is a [`Refusal`] with its place and its reason.
//! - **Running** ([`Filter::run`]) counts its steps. All rules of one request
//!   share one [`Steps`], and a filter that runs out of them is a
//!   [`Failure`]. No filter loops, recurses, reads the outside, or makes a
//!   text longer than one it was given.
//!
//! What a session's rules make of a request is [`decide`]'s: both lists as a
//! [`RuleSet`], what the agent sent as a [`Request`], and a [`Verdict`].
//! Whatever is broken, missing, or in doubt on the way ends with a person.
//! [`lint`] warns of what a rule may do that its writer didn't mean, and
//! [`suggest`] makes rules from a request.
//!
//! # What a filter holds
//!
//! - texts, numbers of zero and up, `true`, `false`, and `null`;
//! - `.`, `.a.b`, `."a b"`, `.["a"]`, `.[0]`, and `.[]`;
//! - `|`, `,`, `//`, `and`, `or`, `not`, `==`, `!=`, `<`, `<=`, `>`, `>=`,
//!   and `( )`;
//! - `any(f)`, `all(f)`, `length`, `type`, `ascii_downcase`,
//!   `startswith("…")`, `endswith("…")`, and `contains("…")`;
//! - `runs("…")`, `mentions("…")`, and `inside(f)`, which mean something else
//!   than in jq or aren't there: the first words of one simple command, a word
//!   anywhere in any command, and every path below a directory. They look at
//!   the request, whatever is before them in a pipe. **`inside` doesn't follow
//!   symbolic links**: it goes by the names in a path alone.
//!
//! # A command of several parts
//!
//! `cargo test && git status` is divided into its parts when every shell would
//! divide it in the same way ([`Joined`], OpenSpec change
//! `agents-rules-joined-commands`), and each part then needs an `allow` rule.
//! A `deny` or an `ask` is tried on the whole and on each part. For a part, a
//! filter sees the request with the part as its `command`, and an `allow` rule
//! has no answer for what tells of the whole: `title`, `rawInput`, and the
//! request as one value. What Codex runs in PowerShell on Windows is read out
//! of its wrapper first, and seen in the same way.
//!
//! [`Filter::run`] knows nothing of parts, since it has the object alone.
//!
//! # Where it differs from jq
//!
//! - For a `deny` or an `ask` rule ([`Mode::Lenient`]), `null` in `startswith`,
//!   `endswith`, and `contains` is `false`, not an error, so a rule about
//!   commands doesn't fail on a request with none. With `not` after it, that
//!   is `true`.
//! - For an `allow` rule ([`Mode::Strict`]), whatever looks at a value that the
//!   request doesn't have, or at the items of a list with none, has no answer
//!   ([`Answer::Unanswered`]), so the rule doesn't match. Only `==` and `!=`
//!   with a `null` that the filter writes, and `//`, are answered.
//! - `contains` looks for a text in a text only.
//! - `<`, `<=`, `>`, and `>=` compare two numbers or two texts. jq has an
//!   order for values of different types, by which a missing number is less
//!   than any other.
//! - `length` of a number is a failure.
//! - `//` doesn't hide an error on its left.
//! - Every value of a filter is worked out, so an error after a `true` is
//!   still an error. Only `any`, `all`, `and`, and `or` stop early, as in jq.
//!
//! All but the first give no value where jq gives one, and that never allows.

// Types R2 and railway R3, R5, R9: a rule is a person's text and a request an
// agent's, and neither may panic it.
#![cfg_attr(not(test), warn(clippy::wildcard_enum_match_arm, clippy::unwrap_used, clippy::expect_used))]
#![forbid(unsafe_code)]

mod command;
mod decide;
mod filter;
mod lint;
mod own;
mod parts;
mod patch;
mod path;
mod read;
mod refusal;
mod relative;
mod request;
mod run;
mod shell;
mod suggest;

pub use decide::{
    Decided, Decision, Fault, FaultWhy, LIST_TEXT, List, ListForm, NAME, RULES, Rule, RuleForm, RuleSet, Verdict, WhyAsked, decide, is_name,
};
pub use filter::Filter;
pub use lint::{Warning, lint};
pub use parts::Joined;
pub use patch::is_diff_of;
pub use refusal::{Refusal, Why};
pub use request::{
    Act, Asked, CommandForm, Facts, Location, McpTool, Offered, OptionKind, PatternSaid, Reading, Request, TerminalCommand, ToolKind, Unclear,
};
pub use run::{Answer, Failure, Kind, Mode, Output, Steps, Unanswered};
pub use shell::{Shell, ShellSaid};
pub use suggest::{Allows, FirstWords, Suggestion, suggest};
