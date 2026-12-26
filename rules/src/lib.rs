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
//! # What a filter holds
//!
//! - texts, numbers of zero and up, `true`, `false`, and `null`;
//! - `.`, `.a.b`, `."a b"`, `.["a"]`, `.[0]`, and `.[]`;
//! - `|`, `,`, `//`, `and`, `or`, `not`, `==`, `!=`, `<`, `<=`, `>`, `>=`,
//!   and `( )`;
//! - `any(f)`, `all(f)`, `length`, `type`, `ascii_downcase`,
//!   `startswith("…")`, `endswith("…")`, and `contains("…")`.
//!
//! # Where it differs from jq
//!
//! - `null` in `startswith`, `endswith`, and `contains` is `false`, not an
//!   error, so a rule about commands doesn't fail on a request with none.
//!   With `not` after it, that is `true`.
//! - `contains` looks for a text in a text only.
//! - `<`, `<=`, `>`, and `>=` compare two numbers or two texts. jq has an
//!   order for values of different types, by which a missing number is less
//!   than any other.
//! - `length` of a number is a failure.
//! - `//` doesn't hide an error on its left.
//! - Every value of a filter is worked out, so an error after a `true` is
//!   still an error. Only `any`, `all`, `and`, and `or` stop early, as in jq.
//!
//! All but the first fail where jq gives a value, and a failure never allows.

// Types R2 and railway R3, R5, R9: a rule is a person's text and a request an
// agent's, and neither may panic it.
#![cfg_attr(not(test), warn(clippy::wildcard_enum_match_arm, clippy::unwrap_used, clippy::expect_used))]
#![forbid(unsafe_code)]

mod filter;
mod read;
mod refusal;
mod run;

pub use filter::Filter;
pub use refusal::{Refusal, Why};
pub use run::{Failure, Kind, Output, Steps};
