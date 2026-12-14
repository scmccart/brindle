//! The agent's goal in an agent zone (OpenSpec change
//! `agents-air-background-work`, decision 12): its line first in the plans
//! area (gap G25, the Plan pattern's line), and the actions the palette
//! offers on it.
//!
//! A whole pure module (`fcis R1`–`R3`): plain values in and out.

use crate::agent::transcript::{Goal, GoalAction, GoalStatus};

/// The goal's line: `Goal: OBJECTIVE`, its status and what the agent said
/// it used, running while the goal is active. No content and no buttons:
/// the palette holds the controls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalLine {
    pub title: String,
    pub description: String,
    pub running: bool,
}

/// [`GoalLine`] of `goal`: the description is the status, then the tokens
/// used (`of BUDGET` after them when a budget is sent) and the time run,
/// each when the agent sends it (Codex does; Claude sends neither).
pub fn goal_line(goal: &Goal) -> GoalLine {
    let mut parts = vec![goal.status.name().to_string()];
    if let Some(tokens) = goal.tokens {
        match goal.budget {
            Some(budget) => parts.push(format!("{tokens} tokens of {budget}")),
            None => parts.push(format!("{tokens} tokens")),
        }
    }
    if let Some(seconds) = goal.seconds {
        parts.push(duration_words(seconds));
    }
    GoalLine {
        title: format!("Goal: {}", goal.objective),
        description: parts.join(" · "),
        running: goal.status == GoalStatus::Active,
    }
}

/// `seconds` as the goal's line says them: `17s`, `2m 5s`, `1h 2m`.
fn duration_words(seconds: u64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match (hours, minutes) {
        (0, 0) => format!("{seconds}s"),
        (0, minutes) => format!("{minutes}m {seconds}s"),
        (hours, minutes) => format!("{hours}h {minutes}m"),
    }
}

/// The actions the palette offers on `goal`, in [`GoalAction::ALL`]'s
/// order: each the agent advertised and that it would take now, pause
/// while the goal is active, resume while it is paused, and clear while
/// it is held at all.
pub fn goal_actions(goal: Option<&Goal>) -> Vec<GoalAction> {
    let Some(goal) = goal else { return Vec::new() };
    GoalAction::ALL
        .into_iter()
        .filter(|action| goal.actions.contains(action))
        .filter(|action| match action {
            GoalAction::Pause => goal.status == GoalStatus::Active,
            GoalAction::Resume => goal.status == GoalStatus::Paused,
            GoalAction::Clear => true,
        })
        .collect()
}

/// What a goal action does, for its refusal: `the goal wasn't paused`.
pub fn action_done(action: GoalAction) -> &'static str {
    match action {
        GoalAction::Pause => "paused",
        GoalAction::Resume => "resumed",
        GoalAction::Clear => "cleared",
    }
}

/// Whether `/goal`'s suggestion row reads `On` (decision 12): a goal is
/// held and not complete.
pub fn goal_on(goal: Option<&Goal>) -> bool {
    goal.is_some_and(|goal| goal.status != GoalStatus::Complete)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goal(status: GoalStatus) -> Goal {
        Goal { objective: "Ship".into(), status, tokens: None, budget: None, seconds: None, actions: Vec::new() }
    }

    /// The spec's "Codex's goal" and "Claude's goal".
    #[test]
    fn the_line_is_the_objective_then_the_status_and_what_was_used() {
        let codex = Goal { tokens: Some(6149), seconds: Some(17), ..goal(GoalStatus::Active) };
        assert_eq!(
            goal_line(&codex),
            GoalLine { title: "Goal: Ship".into(), description: "active · 6149 tokens · 17s".into(), running: true }
        );
        let claude = goal(GoalStatus::Active);
        assert_eq!(goal_line(&claude).description, "active");
        let budgeted = Goal { tokens: Some(10), budget: Some(500), seconds: Some(3725), ..goal(GoalStatus::Paused) };
        assert_eq!(goal_line(&budgeted).description, "paused · 10 tokens of 500 · 1h 2m");
        assert!(!goal_line(&budgeted).running, "only an active goal runs");
        let no_tokens = Goal { budget: Some(500), seconds: Some(125), ..goal(GoalStatus::Complete) };
        assert_eq!(goal_line(&no_tokens).description, "complete · 2m 5s", "a budget alone says nothing");
    }

    /// Each status's word, and only an active goal running.
    #[test]
    fn each_status_reads_its_word() {
        for (status, word) in [
            (GoalStatus::Active, "active"),
            (GoalStatus::Paused, "paused"),
            (GoalStatus::Blocked, "blocked"),
            (GoalStatus::Limited, "limited"),
            (GoalStatus::Complete, "complete"),
        ] {
            let line = goal_line(&goal(status));
            assert_eq!((line.description.as_str(), line.running), (word, status == GoalStatus::Active));
        }
    }

    /// The spec's "The goal's actions": an active goal with `set` and
    /// `clear` advertised offers Clear alone; Codex's all four offer the
    /// one its status takes.
    #[test]
    fn the_palette_offers_what_the_agent_advertised_and_would_take() {
        assert_eq!(goal_actions(None), []);
        let claude = Goal { actions: vec![GoalAction::Clear], ..goal(GoalStatus::Active) };
        assert_eq!(goal_actions(Some(&claude)), [GoalAction::Clear]);
        let codex = Goal { actions: GoalAction::ALL.to_vec(), ..goal(GoalStatus::Active) };
        assert_eq!(goal_actions(Some(&codex)), [GoalAction::Pause, GoalAction::Clear]);
        let paused = Goal { status: GoalStatus::Paused, ..codex.clone() };
        assert_eq!(goal_actions(Some(&paused)), [GoalAction::Resume, GoalAction::Clear]);
        let complete = Goal { status: GoalStatus::Complete, ..codex };
        assert_eq!(goal_actions(Some(&complete)), [GoalAction::Clear]);
    }

    #[test]
    fn goal_is_on_while_held_and_not_complete() {
        assert!(!goal_on(None));
        assert!(goal_on(Some(&goal(GoalStatus::Paused))));
        assert!(!goal_on(Some(&goal(GoalStatus::Complete))));
    }
}
