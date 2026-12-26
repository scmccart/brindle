//! The core's ACP client, as pure code (design decisions 4, 5 and 8 of the
//! OpenSpec change `agents-sessions`): the core's shell feeds an agent's
//! stdout through these and writes what they return to its stdin, and never
//! decodes ACP itself. Only this directory names `agent_client_protocol_schema`
//! (`ports R3`, `only_the_acp_modules_name_the_schema_crate`), and within it
//! only the version's own module names that version (`ports R14`,
//! `acp_versions_stay_in_their_modules`).
//!
//! - [`envelope`]: the JSON-RPC envelope ([`envelope::Message`], decoded by
//!   hand), with no ACP version in it.
//! - [`forms`]: what the reducer reads and asks to be written, in Brindle's
//!   own closed types, whatever the version.
//! - [`dialect`]: the version a session speaks ([`dialect::Dialect`]), and
//!   the only `match` on it.
//! - [`v1`]: ACP v1 decoded into the forms through the schema crate's types,
//!   and the forms' requests encoded as v1 lines.
//! - [`diff`]: a file change's hunks from its old and new text.
//! - [`limits`]: the bounds on what a session holds and sends, and the
//!   invariants they add up to (every event fits a frame, every
//!   checkpoint fits a holder).
//! - [`lines`]: stdout split into bounded lines ([`lines::Lines`]).
//! - [`scan`]: the top level of a line too long to keep, read in bounded
//!   state ([`scan::Scan`]), so its request is answered.
//! - [`plain`]: a command's output as plain text.
//! - [`rpc`]: the request bookkeeping ([`rpc::Rpc`]), which keeps the
//!   session's dialect and takes each line from it.
//! - [`share`]: one agent process's connection, shared by its members (OpenSpec
//!   change `agents-shared-process`): the greeting sent once, request id
//!   slots, each line routed to its member, fork records and the input room,
//!   and the agent's quota (OpenSpec change `agents-quota-status`).
//! - [`quota`]: when the process is asked for its quota ([`quota::QuotaWatch`]).
//! - [`remote_control`]: what Claude's adapter says of Remote Control, read
//!   from its words (OpenSpec change `agents-remote-control`).
//! - [`reduce`]: the reducer ([`reduce::step`] over a [`reduce::AgentSession`]),
//!   which turns the agent's stdout, the client's commands and the holder's
//!   events into transcript events, stdin bytes, replies and checkpoints.
//! - [`checkpoint`]: an [`reduce::AgentSession`] encoded for its holder and
//!   decoded by the next core ([`checkpoint::adopt_with`]), or adopted as a
//!   conversation that could not be restored.
//!
//! Each is a whole pure module (`fcis` R2, R3; `PURE_MODULES`).

pub mod air;
pub mod base64;
pub mod checkpoint;
pub mod dialect;
pub mod diff;
pub mod patch;
pub mod envelope;
pub mod forms;
pub mod limits;
pub mod lines;
pub mod plain;
pub mod quota;
pub mod reduce;
pub mod remote_control;
pub mod rpc;
pub mod scan;
pub mod share;
pub mod uri;
pub mod v1;
