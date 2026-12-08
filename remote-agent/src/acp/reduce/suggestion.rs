//! The agent's predicted next prompt (OpenSpec change
//! `agents-air-extensions`, decision 8): ACP's `prompt_suggestions_update`
//! and AIR's `_meta.promptSuggestions` set one suggestion, the standard
//! form preferred once it has arrived; `Suggested` is emitted only when the
//! text changes, so the same prediction in both forms shows once. Off, both
//! are dropped. `send_prompt` clears it. Pure, as the rest of the reducer.

use brindle_remote_protocol::client::Suggestions;
use brindle_transcript::{Event, clean};

use crate::acp::forms::SuggestionForm;
use crate::acp::limits::MAX_SUGGESTION;

use super::Step;
use super::text::cut_at;

/// Whether a prediction in form `from` is taken: never with predictions
/// off, the `_meta` form not once the standard one has been seen, and
/// neither while a turn the server sent is live.
pub(super) fn takes(suggestions: Suggestions, from: SuggestionForm, standard_seen: bool, running: bool) -> bool {
    let form = match from {
        SuggestionForm::Standard => true,
        SuggestionForm::Meta => !standard_seen,
    };
    suggestions.is_on() && form && !running
}

/// A prediction's text as the log keeps it: cleaned and cut at
/// [`MAX_SUGGESTION`], none when blank.
pub(super) fn kept(text: Option<String>) -> Option<String> {
    let text = cut_at(clean(&text?), MAX_SUGGESTION).0;
    (!text.trim().is_empty()).then_some(text)
}

impl Step<'_> {
    /// A prediction in form `from`: `text`, or none to clear.
    pub(super) fn suggested(&mut self, text: Option<String>, from: SuggestionForm) {
        let seen = self.s.process.standard_seen.0;
        if from == SuggestionForm::Standard {
            self.s.process.standard_seen.0 = true;
        }
        if !takes(self.s.suggestions, from, seen, self.running()) {
            return;
        }
        let text = kept(text);
        if text.as_deref() != self.s.transcript.suggestion() {
            self.emit(Event::Suggested { text });
        }
    }
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::{Value, json};

    use super::super::harness::*;
    use super::super::*;
    use super::*;

    fn standard(texts: &[&str]) -> String {
        let suggestions: Vec<Value> = texts
            .iter()
            .map(|text| json!({"prompt": [{"type": "text", "text": text}]}))
            .collect();
        update(json!({"sessionUpdate": "prompt_suggestions_update", "suggestions": suggestions}))
    }

    fn meta(text: &str) -> String {
        update(json!({"sessionUpdate": "session_info_update",
                      "_meta": {"promptSuggestions": {"suggestions": [{"text": text}]}}}))
    }

    fn suggestion(agent: &Agent) -> Option<&str> {
        agent.s.transcript().suggestion()
    }

    #[test]
    fn the_rule_for_taking_a_prediction() {
        use SuggestionForm::{Meta, Standard};
        assert!(takes(Suggestions::On, Standard, false, false));
        assert!(takes(Suggestions::On, Standard, true, false));
        assert!(takes(Suggestions::On, Meta, false, false));
        assert!(!takes(Suggestions::On, Meta, true, false));
        assert!(!takes(Suggestions::On, Standard, false, true));
        assert!(!takes(Suggestions::On, Meta, false, true));
        assert!(!takes(Suggestions::Off, Standard, false, false));
        assert!(!takes(Suggestions::Off, Meta, false, false));
    }

    #[test]
    fn a_kept_prediction_is_cleaned_cut_and_never_blank() {
        assert_eq!(kept(None), None);
        assert_eq!(kept(Some(" \n".into())), None);
        assert_eq!(kept(Some("a\u{1b}b".into())).as_deref(), Some("a\u{fffd}b"));
        let long = kept(Some("\u{1b}".repeat(MAX_SUGGESTION))).unwrap();
        assert!(long.len() <= MAX_SUGGESTION);
        let event = Event::Suggested { text: kept(Some("\u{1}\"".repeat(MAX_SUGGESTION))) };
        assert!(event.encoded_len() <= crate::acp::limits::SUGGESTED_EVENT);
    }

    #[test]
    fn the_standard_form_sets_changes_and_clears_the_prediction() {
        let mut agent = Agent::ready();
        assert_eq!(shape(&agent.feed(&standard(&["Run the tests"])).events), ["suggested"]);
        assert_eq!(suggestion(&agent), Some("Run the tests"));
        // The same text again: nothing.
        assert!(agent.feed(&standard(&["Run the tests"])).events.is_empty());
        assert_eq!(shape(&agent.feed(&standard(&["Commit"])).events), ["suggested"]);
        assert_eq!(shape(&agent.feed(&standard(&[])).events), ["suggestion cleared"]);
        assert_eq!(suggestion(&agent), None);
    }

    #[test]
    fn the_meta_form_alone_sets_the_prediction() {
        let mut agent = Agent::ready();
        assert_eq!(shape(&agent.feed(&meta("Run the tests")).events), ["suggested"]);
        assert_eq!(suggestion(&agent), Some("Run the tests"));
        // Not kept again in the conversation's details.
        let details = &agent.s.transcript().conversation().unwrap().details.info;
        assert!(details.get("_meta").is_none(), "{details:?}");
    }

    #[test]
    fn both_forms_with_one_text_give_one_suggested() {
        let mut agent = Agent::ready();
        let mut events = agent.feed(&standard(&["Run the tests"])).events;
        events.extend(agent.feed(&meta("Run the tests")).events);
        assert_eq!(shape(&events), ["suggested"]);
    }

    #[test]
    fn after_the_standard_form_the_meta_form_is_ignored() {
        let mut agent = Agent::ready();
        agent.feed(&standard(&["Run the tests"]));
        assert!(agent.feed(&meta("Something else")).events.is_empty());
        assert_eq!(suggestion(&agent), Some("Run the tests"));
        // A meta form first, then the standard form: it replaces it.
        let mut agent = Agent::ready();
        agent.feed(&meta("One"));
        assert_eq!(shape(&agent.feed(&standard(&["Two"])).events), ["suggested"]);
        assert!(agent.feed(&meta("Three")).events.is_empty());
        assert_eq!(suggestion(&agent), Some("Two"));
    }

    #[test]
    fn a_sent_prompt_clears_it_and_a_live_turn_ignores_predictions() {
        let mut agent = Agent::ready();
        agent.feed(&standard(&["Run the tests"]));
        let out = agent.prompt("Run the tests");
        assert_eq!(shape(&out.events)[0], "suggestion cleared");
        assert_eq!(suggestion(&agent), None);
        assert!(agent.feed(&standard(&["Late"])).events.is_empty());
        assert!(agent.feed(&meta("Late")).events.is_empty());
        let id = agent.prompt_id();
        agent.end(id, "end_turn");
        assert_eq!(shape(&agent.feed(&standard(&["Next"])).events), ["suggested"]);
        // A prompt with no prediction set clears nothing.
        let mut agent = Agent::ready();
        assert!(!shape(&agent.prompt("hi").events).contains(&"suggestion cleared".to_owned()));
    }

    /// `agent-sessions`' "Predicted prompts can be turned off": neither
    /// form gives a `Suggested`, and every start asks for none.
    #[test]
    fn off_drops_both_forms_and_asks_for_none() {
        let mut agent = Agent::new();
        agent.s.set_suggestions(Suggestions::Off);
        agent.step(Input::Spawned);
        agent.feed(&result(1, json!({"protocolVersion": 1})));
        assert_eq!(
            agent.last("session/new")["params"]["_meta"]["claudeCode"]["options"]["promptSuggestions"],
            false
        );
        agent.feed(&result(2, json!({"sessionId": "s1"})));
        assert!(agent.feed(&standard(&["Run the tests"])).events.is_empty());
        assert!(agent.feed(&meta("Run the tests")).events.is_empty());
        assert_eq!(suggestion(&agent), None);
        // `_meta.promptSuggestions` is still taken out of the details.
        let details = &agent.s.transcript().conversation().unwrap().details.info;
        assert!(details.get("_meta").is_none(), "{details:?}");
        // On (the default), no start carries the key.
        let agent = Agent::ready();
        assert!(agent.last("session/new")["params"].get("_meta").is_none());
    }

    #[test]
    fn off_asks_for_none_on_a_load_and_a_resume() {
        for (capabilities, method) in [(load_only(), "session/load"), (resume_only(), "session/resume")] {
            let mut agent = Agent::ended();
            agent.s.set_suggestions(Suggestions::Off);
            let id = agent.restart();
            agent.feed(&initialized(id, capabilities));
            assert_eq!(
                agent.last(method)["params"]["_meta"]["claudeCode"]["options"]["promptSuggestions"],
                false,
                "{method}"
            );
        }
    }

    #[test]
    fn a_muted_replay_ignores_the_meta_form() {
        let mut agent = Agent::muted_load();
        assert!(agent.feed(&meta("Replayed")).events.is_empty());
        assert_eq!(suggestion(&agent), None);
    }
}
