//! The conversation list of an agent zone (OpenSpec change
//! `agents-model-state-ownership`, decision 3): the zone's copy of the
//! entries, their renders and blocks, the step groups, the facts kept as
//! copies are applied, and the attachment rows.

pub(super) mod blocks;
pub(super) mod change;
pub(super) mod facts;
pub(super) mod steps;
