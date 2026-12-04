//! What the agent says of its session (OpenSpec changes
//! `agents-session-title`, `agents-session-info` decisions 3 and 14):
//! `session_info_update` and `usage_update` applied to the log's
//! conversation, every key kept. A known field is typed (the title, the
//! usage, `updatedAt`, the cost); every other key, `_meta` included, is
//! merged into the conversation's `SessionDetails` as sent. An update
//! never clears what it leaves out. Pure, as the rest of the reducer.

use brindle_remote_protocol::serde_json::{self, Map, Value};
use brindle_transcript::{Conversation, Cost, Event};

use crate::acp::forms::{CostForm, InfoUpdate, Patch, UsageUpdate};
use crate::acp::limits::{DETAILS_LIMIT, MAX_CURRENCY, MAX_UPDATED_AT};

use super::Step;
use super::text::session_title;

impl Step<'_> {
    /// A `session_info_update` for ACP session `session`: the
    /// conversation again when it changes, else nothing. Before the agent
    /// gave the session (no conversation in the log, or another
    /// session's), it names nothing Brindle knows.
    pub(super) fn session_info(&mut self, session: &str, update: InfoUpdate) {
        let Some(current) = self.own_conversation(session) else {
            return;
        };
        let mut next = current.clone();
        let InfoUpdate {
            title,
            updated_at,
            mut rest,
        } = update;
        match title {
            Patch::Keep => {}
            Patch::Clear => next.title = None,
            Patch::Set(raw) => next.title = session_title(&raw),
        }
        match updated_at {
            Patch::Keep => {}
            Patch::Clear => next.details.updated_at = None,
            Patch::Set(time) if typed_time(&time) => next.details.updated_at = Some(time),
            // Kept as sent, with the rest (decision 14).
            Patch::Set(time) => {
                rest.insert("updatedAt".into(), Value::String(time));
            }
        }
        let omitted = merge(&mut next.details.info, rest);
        next.details.omitted = next.details.omitted.saturating_add(omitted);
        self.renamed(current, next);
    }

    /// A `usage_update` for ACP session `session`: the conversation again
    /// when it changes, else nothing (Claude's repeats with the same
    /// numbers and `_meta` send nothing).
    pub(super) fn usage(&mut self, session: &str, update: UsageUpdate) {
        let Some(current) = self.own_conversation(session) else {
            return;
        };
        let mut next = current.clone();
        let UsageUpdate {
            usage,
            cost,
            mut rest,
        } = update;
        next.usage = Some(usage);
        match cost {
            Patch::Keep => {}
            Patch::Clear => next.details.cost = None,
            Patch::Set(form) => match typed_cost(form) {
                Ok(cost) => next.details.cost = Some(cost),
                Err(raw) => {
                    rest.insert("cost".into(), raw);
                }
            },
        }
        let omitted = merge(&mut next.details.usage, rest);
        next.details.omitted = next.details.omitted.saturating_add(omitted);
        self.renamed(current, next);
    }

    /// The log's conversation, when it is ACP session `session`'s.
    fn own_conversation(&self, session: &str) -> Option<Conversation> {
        self.s
            .transcript
            .conversation()
            .filter(|conversation| conversation.id == session)
            .cloned()
    }

    /// `next` as the conversation, when it differs from `current`.
    fn renamed(&mut self, current: Conversation, next: Conversation) {
        if next != current {
            self.emit(Event::Conversation { conversation: next });
        }
    }
}

/// Whether `time` is kept typed: at most [`MAX_UPDATED_AT`] bytes, not
/// empty, with no control character. Any other is kept raw.
fn typed_time(time: &str) -> bool {
    !time.is_empty() && time.len() <= MAX_UPDATED_AT && !time.chars().any(char::is_control)
}

/// The cost, typed when its currency is at most [`MAX_CURRENCY`] bytes, not
/// empty and with no control character; else the cost as sent, to keep
/// raw.
fn typed_cost(form: CostForm) -> Result<Cost, Value> {
    let CostForm { amount, currency } = form;
    if !currency.is_empty()
        && currency.len() <= MAX_CURRENCY
        && !currency.chars().any(char::is_control)
    {
        return Ok(Cost { amount, currency });
    }
    let mut raw = Map::new();
    raw.insert("amount".into(), Value::Number(amount));
    raw.insert("currency".into(), Value::String(currency));
    Err(Value::Object(raw))
}

/// Merges an update's other keys into the kept ones (decision 14): each
/// key replaces its value, except `_meta`, whose own keys (each agent's
/// namespace, such as `codex` or `_claude/rateLimit`) each replace theirs,
/// so a `_meta` naming only the model keeps the rate limits an earlier one
/// gave. A key, or a namespace, that would take the map past
/// [`DETAILS_LIMIT`] encoded is left out and the map stays as it was;
/// returns how many were.
pub(super) fn merge(kept: &mut Map<String, Value>, rest: Map<String, Value>) -> u64 {
    let mut omitted = 0;
    for (key, value) in rest {
        let by_namespace = key == "_meta"
            && value.is_object()
            && matches!(kept.get(&key), Some(Value::Object(_)) | None);
        if by_namespace && let Value::Object(namespaces) = value {
            for (namespace, value) in namespaces {
                let meta = kept
                    .entry(key.clone())
                    .or_insert_with(|| Value::Object(Map::new()));
                let Value::Object(meta) = meta else {
                    continue;
                };
                let before = meta.insert(namespace.clone(), value);
                if encoded_len(kept) > DETAILS_LIMIT {
                    if let Some(Value::Object(meta)) = kept.get_mut(&key) {
                        match before {
                            Some(before) => meta.insert(namespace, before),
                            None => meta.remove(&namespace),
                        };
                        if meta.is_empty() {
                            kept.remove(&key);
                        }
                    }
                    omitted += 1;
                }
            }
            continue;
        }
        let before = kept.insert(key.clone(), value);
        if encoded_len(kept) > DETAILS_LIMIT {
            match before {
                Some(before) => kept.insert(key, before),
                None => kept.remove(&key),
            };
            omitted += 1;
        }
    }
    omitted
}

fn encoded_len(map: &Map<String, Value>) -> usize {
    serde_json::to_vec(map).map_or(usize::MAX, |bytes| bytes.len())
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::json;

    use super::*;

    fn map(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Array(_) => {
                panic!("not an object")
            }
        }
    }

    #[test]
    fn a_key_replaces_its_value_and_meta_merges_by_namespace() {
        let mut kept = Map::new();
        let rest = map(
            json!({"_meta": {"_claude/model": "opus", "_claude/rateLimit": {"status": "allowed", "utilization": 0.5}}, "future": 1}),
        );
        assert_eq!(merge(&mut kept, rest), 0);
        // A later update naming only the model keeps the rate limits.
        let rest = map(json!({"_meta": {"_claude/model": "sonnet"}}));
        assert_eq!(merge(&mut kept, rest), 0);
        assert_eq!(
            Value::Object(kept.clone()),
            json!({"_meta": {"_claude/model": "sonnet", "_claude/rateLimit": {"status": "allowed", "utilization": 0.5}}, "future": 1})
        );
        // A namespace is replaced whole: Codex's idle status has no flags.
        let mut codex = map(
            json!({"_meta": {"codex": {"threadStatus": {"type": "active", "activeFlags": ["waitingOnApproval"]}}}}),
        );
        merge(
            &mut codex,
            map(json!({"_meta": {"codex": {"threadStatus": {"type": "idle"}}}})),
        );
        assert_eq!(
            Value::Object(codex),
            json!({"_meta": {"codex": {"threadStatus": {"type": "idle"}}}})
        );
        // A `_meta` that isn't an object replaces the kept one, and one
        // after it merges again.
        merge(&mut kept, map(json!({"_meta": 7})));
        assert_eq!(kept["_meta"], json!(7));
        merge(&mut kept, map(json!({"_meta": {"a": 1}})));
        assert_eq!(kept["_meta"], json!({"a": 1}));
        // `null` is a value the agent sent, kept.
        merge(&mut kept, map(json!({"future": null})));
        assert_eq!(kept["future"], Value::Null);
    }

    #[test]
    fn what_would_pass_the_bound_is_left_out_and_counted() {
        let mut kept = Map::new();
        let big = "x".repeat(DETAILS_LIMIT / 2);
        let rest = map(json!({"a": big, "b": big, "c": 1}));
        // `a` fits, `b` would pass the bound, `c` still fits.
        assert_eq!(merge(&mut kept, rest), 1);
        assert_eq!(kept.keys().collect::<Vec<_>>(), ["a", "c"]);
        assert!(encoded_len(&kept) <= DETAILS_LIMIT);
        // By namespace in `_meta`: the one that fits stays.
        let mut kept = Map::new();
        let rest = map(json!({"_meta": {"big": "x".repeat(DETAILS_LIMIT), "small": 1}}));
        assert_eq!(merge(&mut kept, rest), 1);
        assert_eq!(Value::Object(kept.clone()), json!({"_meta": {"small": 1}}));
        // A larger value for a kept key leaves the kept one.
        assert_eq!(
            merge(
                &mut kept,
                map(json!({"_meta": {"small": "x".repeat(DETAILS_LIMIT)}}))
            ),
            1
        );
        assert_eq!(kept["_meta"]["small"], json!(1));
        // A `_meta` alone too large leaves none.
        let mut kept = Map::new();
        assert_eq!(
            merge(
                &mut kept,
                map(json!({"_meta": {"big": "x".repeat(DETAILS_LIMIT)}}))
            ),
            1
        );
        assert!(kept.is_empty(), "{kept:?}");
    }

    #[test]
    fn a_time_and_a_cost_are_typed_within_their_bounds() {
        assert!(typed_time("2026-11-28T21:58:12.413Z"));
        assert!(!typed_time(""));
        assert!(!typed_time(&"9".repeat(MAX_UPDATED_AT + 1)));
        assert!(!typed_time("2026\n11"));
        let form = |currency: &str| CostForm {
            amount: serde_json::Number::from_f64(0.25).expect("finite"),
            currency: currency.into(),
        };
        assert_eq!(
            typed_cost(form("USD")),
            Ok(Cost {
                amount: serde_json::Number::from_f64(0.25).expect("finite"),
                currency: "USD".into(),
            })
        );
        for bad in ["", "\u{7}", &"E".repeat(MAX_CURRENCY + 1)] {
            assert_eq!(
                typed_cost(form(bad)),
                Err(json!({"amount": 0.25, "currency": bad}))
            );
        }
    }
}
