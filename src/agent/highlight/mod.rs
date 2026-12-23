//! Syntax colours for code in agent zones (OpenSpec change
//! `agents-code-highlighting`): a code text in, spans of seven colour roles
//! out, computed off the UI thread and drawn by `brindle-ui` as runs of the
//! text it already has.
//!
//! - [`language`]: which language a fence's word or a file's path names.
//! - [`scopes`]: which role a TextMate scope stack is drawn in.
//! - [`engine`]: the tokenizer, and the only file that names the grammar
//!   crates.
//! - [`cache`]: what a zone has highlighted and still has to, as a
//!   GPUI-free model.
//! - [`sides`]: a diff's hunks as the old and new text they are made of.
//!
//! Highlighting is a drawing of what Brindle already holds: it changes no
//! text, sends nothing and saves nothing (`process R1`–`R3`, `R12`).

#![allow(dead_code, reason = "the shell that asks for highlights follows (agents-code-highlighting, group 4)")]

pub mod cache;
pub mod engine;
pub mod language;
pub mod scopes;
pub mod sides;
