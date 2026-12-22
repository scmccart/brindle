//! What the reducer reports to the usage ledger (OpenSpec change
//! `agents-usage-ledger`, design decision 6): [`Output::usage`], filled at
//! each prompt answer (its tokens per model and one turn), at each
//! `usage_update` whose typed cost changed (the cost, and Claude's
//! `_claude/rateLimit`), and at each read beside the agent that changed
//! the conversation (Codex's rollout total and `rate_limits`, Copilot's
//! sums, Claude's sums per model). What each figure is comes from [`usage::kind_of`]; the reducer
//! keeps no running totals, the ledger holds the last values. Pure, as the
//! rest of the reducer.
//!
//! The reports name no profile and no time: the core's shell, which holds
//! the session's profile and reads the clock, sets both as it applies them.

use brindle_remote_protocol::client::BillingSetting;
use brindle_remote_protocol::serde_json::{Map, Value};
use brindle_transcript::{OptionCategory, OptionControl};

use crate::acp::forms::{AnswerUsage, Tokens};
use crate::agent_files::Source;
use crate::usage::{
    self, ConversationRef, Counted, Currency, Figures, FiguresReport, Kind, LimitSource, LimitsReport, Nano, Origin,
    PlanReport, Reported, RunId, Scope, UsageReport,
};

use super::Step;
use super::lifecycle::{Phase, ReplayEnd};

/// What the ledger's reports need to know of the session (decision 4):
/// the agent process's run, set by the core's shell at each start of an
/// agent process; the agent's `initialize` name and title; and how the
/// session came to run its conversation. Checkpointed whole as `usage`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageFacts {
    pub(in crate::acp) run: Option<RunId>,
    /// `agentInfo.name`, empty when the agent sent none.
    pub(in crate::acp) agent: String,
    pub(in crate::acp) title: Option<String>,
    pub(in crate::acp) origin: Origin,
    /// How the profile says its agent is paid for (`SPAWN_AGENT`'s and
    /// `AGENT_RESTART`'s `billing`; OpenSpec change `agents-billing-plan`,
    /// decision 2).
    pub(in crate::acp) billing: BillingSetting,
}

impl Default for UsageFacts {
    fn default() -> Self {
        Self {
            run: None,
            agent: String::new(),
            title: None,
            origin: Origin::New,
            billing: BillingSetting::Auto,
        }
    }
}

impl Step<'_> {
    /// A prompt's answer: its tokens, per model when the answer lists
    /// them, else under the current model option's value, and one turn,
    /// on the main model's row (the listed model with the most tokens).
    pub(super) fn report_answer(&mut self, answer: AnswerUsage) {
        let source = self.s.files_source;
        let holds = usage::input_holds_cache(source, Reported::PromptUsage);
        let token_kind = usage::kind_of(source, Reported::PromptUsage).kind(self.s.usage.run);
        let main = answer
            .models
            .iter()
            .max_by_key(|(_, tokens)| tokens_sum(tokens))
            .map(|(model, _)| model.clone())
            .or_else(|| self.option_model());
        let mut reports = Vec::new();
        if let Some(kind) = token_kind {
            if answer.models.is_empty() {
                if let Some(tokens) = &answer.tokens {
                    reports.push((self.option_model(), kind, figures_of(tokens, holds)));
                }
            } else {
                for (model, tokens) in &answer.models {
                    reports.push((Some(model.clone()), kind, figures_of(tokens, holds)));
                }
            }
        }
        if let Some(kind) = usage::kind_of(source, Reported::Turns).kind(self.s.usage.run) {
            let turn = Figures {
                turns: Some(1),
                ..Figures::default()
            };
            reports.push((main, kind, turn));
        }
        for (model, kind, figures) in reports {
            self.report_figures(model, kind, figures);
        }
    }

    /// A `usage_update` changed the conversation from `before` to `after`
    /// (their `details`): its typed cost when that changed, paid for as the
    /// session's agent is now (`agents-billing-plan`, decision 3) and on the
    /// row of `model`, the one the update names, else the model option's
    /// value (decision 11), and Claude's rate limits when they changed.
    /// Nothing during a load's replay: the replayed figures are an earlier
    /// process's.
    pub(super) fn report_usage_update(
        &mut self,
        before: &brindle_transcript::Conversation,
        after: &brindle_transcript::Conversation,
        model: Option<String>,
    ) {
        if self.replaying() {
            return;
        }
        if before.details.cost != after.details.cost
            && let Some(cost) = &after.details.cost
            && let (Some(currency), Some(nano)) = (Currency::new(&cost.currency), Nano::from_decimal(&cost.amount.to_string()))
            && let Some(kind) = usage::kind_of(self.s.files_source, Reported::Cost).kind(self.s.usage.run)
        {
            let billing = usage::billing_of(self.s.usage.billing, self.s.login.as_ref());
            let model = model.or_else(|| self.option_model());
            self.report(model, Scope::Whole, kind, Counted::Cost { currency, nano, billing });
        }
        let limits = |conversation: &brindle_transcript::Conversation| {
            conversation.details.usage.get("_meta").and_then(|meta| meta.get("_claude/rateLimit")).cloned()
        };
        if let Some(value) = limits(after)
            && limits(before).as_ref() != Some(&value)
        {
            self.report_limits(LimitSource::Claude, value);
        }
    }

    /// A read beside the agent replaced `source`'s entry, `before` (none
    /// the first time) by `after`: Codex's rollout total and limits,
    /// Copilot's sums, each when it changed.
    pub(super) fn report_files(&mut self, source: Source, before: Option<&Map<String, Value>>, after: &Map<String, Value>) {
        let model = |entry: &Map<String, Value>| entry.get("model").and_then(Value::as_str).map(str::to_owned);
        match source {
            Source::Codex => {
                let total = |entry: &Map<String, Value>| entry.get("total_token_usage").and_then(Value::as_object).cloned();
                if let Some(counts) = total(after)
                    && before.and_then(total).as_ref() != Some(&counts)
                    && let Some(kind) = usage::kind_of(Some(source), Reported::RolloutTotal).kind(self.s.usage.run)
                {
                    let field = |key: &str| counts.get(key).and_then(Value::as_u64);
                    let figures = usage::token_figures(
                        field("input_tokens"),
                        field("output_tokens"),
                        field("cached_input_tokens"),
                        field("cache_write_input_tokens"),
                        field("reasoning_output_tokens"),
                        usage::input_holds_cache(Some(source), Reported::RolloutTotal),
                    );
                    let model = model(after).or_else(|| self.option_model());
                    self.report_figures(model, kind, figures);
                }
                let limits = |entry: &Map<String, Value>| entry.get("rate_limits").filter(|value| value.is_object()).cloned();
                if let Some(value) = limits(after)
                    && before.and_then(limits).as_ref() != Some(&value)
                {
                    self.report_limits(LimitSource::Codex, value);
                }
            }
            Source::Copilot => {
                let Some(kind) = usage::kind_of(Some(source), Reported::Records).kind(self.s.usage.run) else {
                    return;
                };
                let field = |key: &str| after.get(key).and_then(Value::as_u64);
                let tokens = after.get("tokens").and_then(Value::as_object);
                let token = |key: &str| tokens.and_then(|tokens| tokens.get(key)).and_then(Value::as_u64);
                let mut figures = usage::token_figures(
                    token("input"),
                    token("output"),
                    token("cache_read"),
                    token("cache_write"),
                    token("thinking"),
                    usage::input_holds_cache(Some(source), Reported::Records),
                );
                figures.requests = field("records");
                figures.credits_nano = field("credits_nano");
                figures.premium_milli = after.get("cost").and_then(Value::as_f64).and_then(usage::premium_milli);
                let model = model(after).or_else(|| self.option_model());
                self.report_figures(model, kind, figures);
            }
            Source::Claude => {
                // Each model's sums cover that model alone (`Scope::ThisModel`),
                // one report per model whose sums changed (decision 7).
                let Some(kind) = usage::kind_of(Some(source), Reported::Records).kind(self.s.usage.run) else {
                    return;
                };
                let models = |entry: &Map<String, Value>| entry.get("models").and_then(Value::as_object).cloned();
                let Some(after_models) = models(after) else {
                    return;
                };
                let before_models = before.and_then(models).unwrap_or_default();
                let holds = usage::input_holds_cache(Some(source), Reported::Records);
                for (model, sums) in &after_models {
                    if before_models.get(model) == Some(sums) {
                        continue;
                    }
                    let field = |key: &str| sums.get(key).and_then(Value::as_u64);
                    let cache_write = match (field("cache_write_5m"), field("cache_write_1h")) {
                        (None, None) => None,
                        (short, long) => Some(short.unwrap_or(0).saturating_add(long.unwrap_or(0))),
                    };
                    let mut figures = usage::token_figures(
                        field("input"),
                        field("output"),
                        field("cache_read"),
                        cache_write,
                        field("thinking"),
                        holds,
                    );
                    figures.requests = field("requests");
                    self.report_scoped(Some(model.clone()), Scope::ThisModel, kind, figures);
                }
            }
        }
    }

    /// One report of `figures` of `kind` for the log's conversation, on
    /// `model`'s row; nothing before the conversation is known.
    fn report_figures(&mut self, model: Option<String>, kind: Kind, figures: Figures) {
        self.report_scoped(model, Scope::Whole, kind, figures);
    }

    /// [`Step::report_figures`] for figures covering `scope`.
    fn report_scoped(&mut self, model: Option<String>, scope: Scope, kind: Kind, figures: Figures) {
        if !figures.is_empty() {
            self.report(model, scope, kind, Counted::Counts(Box::new(figures)));
        }
    }

    fn report(&mut self, model: Option<String>, scope: Scope, kind: Kind, reported: Counted) {
        let Some(conversation) = self.s.transcript.conversation() else {
            return;
        };
        let facts = &self.s.usage;
        self.out.usage.push(UsageReport::Figures(FiguresReport {
            conversation: ConversationRef {
                agent: facts.agent.clone(),
                title: facts.title.clone(),
                session: conversation.id.clone(),
            },
            profile: None,
            origin: facts.origin,
            model,
            scope,
            kind,
            reported,
        }));
    }

    /// How the agent is paid for by its login just read, for the ledger
    /// (`agents-billing-plan`, decision 7): what a cost counts as from here
    /// on, and the login's label and plan.
    pub(super) fn report_plan(&mut self, login: &brindle_transcript::Login) {
        self.out.usage.push(UsageReport::Plan(PlanReport {
            profile: None,
            agent: self.s.usage.agent.clone(),
            billing: usage::billing_of(self.s.usage.billing, Some(login)),
            label: login.label.clone(),
            plan: login.plan.clone(),
            reported_at: 0,
        }));
    }

    /// The agent's quota for the ledger (OpenSpec change
    /// `agents-quota-status`, decision 6), as the conversation keeps it.
    pub(super) fn report_quota(&mut self, snapshot: &brindle_transcript::QuotaSnapshot) {
        self.push_limits(LimitSource::Quota, snapshot.to_value());
    }

    /// The agent's other limits as it sent them: kept with the conversation
    /// only, not reported, when its process offered quota (decision 6), so
    /// that process's fallback never replaces its quota in the ledger. This
    /// is the one guard: a process that doesn't offer quota reports its
    /// fallback, which the ledger keeps as the latest.
    fn report_limits(&mut self, source: LimitSource, value: Value) {
        if self.s.quota_offered {
            return;
        }
        self.push_limits(source, value);
    }

    fn push_limits(&mut self, source: LimitSource, value: Value) {
        self.out.usage.push(UsageReport::Limits(LimitsReport {
            profile: None,
            agent: self.s.usage.agent.clone(),
            source,
            value,
            reported_at: 0,
        }));
    }

    /// The current value of the session's model option (the option whose
    /// category is `model`), when it is a choice.
    fn option_model(&self) -> Option<String> {
        self.s.transcript.options().iter().find_map(|option| match (&option.category, &option.kind) {
            (OptionCategory::Model, OptionControl::Select { current, .. }) => Some(current.clone()),
            (
                OptionCategory::Mode
                | OptionCategory::Model
                | OptionCategory::ModelConfig
                | OptionCategory::ThoughtLevel
                | OptionCategory::Other { .. },
                OptionControl::Select { .. } | OptionControl::Toggle { .. },
            ) => None,
        })
    }

    /// Whether a `session/load`'s replay is still coming in.
    fn replaying(&self) -> bool {
        matches!(self.s.phase, Phase::Loading { end: ReplayEnd::Open, .. })
    }
}

/// An answer's tokens as the ledger's figures.
fn figures_of(tokens: &Tokens, holds_cache: bool) -> Figures {
    usage::token_figures(tokens.input, tokens.output, tokens.cache_read, tokens.cache_write, tokens.thinking, holds_cache)
}

/// All of a model's tokens, to find the turn's main model.
fn tokens_sum(tokens: &Tokens) -> u64 {
    [tokens.input, tokens.output, tokens.cache_read, tokens.cache_write]
        .into_iter()
        .flatten()
        .fold(0u64, u64::saturating_add)
}

#[cfg(test)]
mod tests {
    use brindle_remote_protocol::serde_json::json;
    use brindle_transcript::{AccountKind, Billing, Login};

    use super::super::harness::*;
    use super::super::{Command, Input, Output};
    use super::*;

    /// Ready in `s1` as the agent named `name`, its model option at
    /// `model`, in agent process run 1.
    fn named(name: &str, capabilities: Value) -> Agent {
        let mut agent = Agent::new();
        agent.spawned();
        agent.s.set_usage_run(RunId(1));
        agent.feed(&result(
            1,
            json!({"protocolVersion": 1, "agentCapabilities": capabilities,
                   "agentInfo": {"name": name, "title": "Its Title", "version": "1.0"}}),
        ));
        agent.feed(&result(
            2,
            json!({"sessionId": "s1", "configOptions": [{"id": "model", "name": "Model", "category": "model",
                "type": "select", "currentValue": "opt-model",
                "options": [{"value": "opt-model", "name": "Opt"}, {"value": "other", "name": "Other"}]}]}),
        ));
        agent
    }

    /// One turn whose answer adds `answer`'s keys to `stopReason`.
    fn answered(agent: &mut Agent, answer: Value) -> Output {
        let id = agent.turn("hi");
        let mut result_value = json!({"stopReason": "end_turn"});
        if let (Some(target), Value::Object(extra)) = (result_value.as_object_mut(), answer) {
            target.extend(extra);
        }
        agent.feed(&result(id, result_value))
    }

    fn figures_reports(out: &Output) -> Vec<&FiguresReport> {
        out.usage
            .iter()
            .filter_map(|report| match report {
                UsageReport::Figures(report) => Some(report),
                UsageReport::Limits(_) | UsageReport::Plan(_) => None,
            })
            .collect()
    }

    /// The figures of a report that isn't a cost's.
    fn counts(report: &FiguresReport) -> &Figures {
        match &report.reported {
            Counted::Counts(figures) => figures,
            Counted::Cost { .. } => panic!("a cost: {report:?}"),
        }
    }

    /// A cost in USD, paid for as `billing` says.
    fn cost(nano: u64, billing: Billing) -> Counted {
        Counted::Cost { currency: Currency::new("USD").unwrap(), nano: Nano::new(nano), billing }
    }

    fn usd_update(amount: f64) -> String {
        update(json!({"sessionUpdate": "usage_update", "used": 1, "size": 2, "cost": {"amount": amount, "currency": "USD"}}))
    }

    /// `agents-billing-plan`, decisions 2, 3 and 7: each cost is paid for
    /// as the session's agent is when it reports it, by the profile when it
    /// says, and each login read tells the ledger how that is.
    #[test]
    fn a_cost_is_reported_as_the_agent_is_paid_for_then() {
        let login = |kind, label: &str| Login { kind, plan: None, label: Some(label.into()) };
        let costs = |out: &Output| figures_reports(out).iter().map(|report| report.reported.clone()).collect::<Vec<_>>();
        let plans = |out: &Output| -> Vec<PlanReport> {
            out.usage.iter().filter_map(|report| if let UsageReport::Plan(plan) = report { Some(plan.clone()) } else { None }).collect()
        };
        let mut agent = named("@agentclientprotocol/claude-agent-acp", json!({}));
        assert_eq!(costs(&agent.feed(&usd_update(0.05))), [cost(50_000_000, Billing::Unknown)], "nothing reported");
        let max = login(AccountKind::Subscription, "Claude Max");
        let out = agent.step(Input::Login(&max));
        assert_eq!(
            plans(&out),
            [PlanReport {
                profile: None,
                agent: "@agentclientprotocol/claude-agent-acp".into(),
                billing: Billing::Subscription,
                label: Some("Claude Max".into()),
                plan: None,
                reported_at: 0,
            }]
        );
        assert!(agent.step(Input::Login(&max)).usage.is_empty(), "once a change");
        assert_eq!(costs(&agent.feed(&usd_update(0.10))), [cost(100_000_000, Billing::Subscription)]);
        agent.step(Input::Login(&login(AccountKind::ApiKey, "Anthropic API key")));
        assert_eq!(costs(&agent.feed(&usd_update(0.25))), [cost(250_000_000, Billing::Billed)]);
        // The profile decides, whatever the login is.
        agent.s.set_billing(BillingSetting::Subscription);
        assert_eq!(costs(&agent.feed(&usd_update(0.30))), [cost(300_000_000, Billing::Subscription)]);
        agent.s.set_billing(BillingSetting::Api);
        let out = agent.step(Input::Login(&max));
        assert_eq!(plans(&out).iter().map(|plan| plan.billing).collect::<Vec<_>>(), [Billing::Billed]);
        assert_eq!(costs(&agent.feed(&usd_update(0.35))), [cost(350_000_000, Billing::Billed)]);
    }

    fn limits_reports(out: &Output) -> Vec<&LimitsReport> {
        out.usage
            .iter()
            .filter_map(|report| match report {
                UsageReport::Limits(report) => Some(report),
                UsageReport::Figures(_) | UsageReport::Plan(_) => None,
            })
            .collect()
    }

    fn turn() -> Figures {
        Figures {
            turns: Some(1),
            ..Figures::default()
        }
    }

    fn tokens(input: u64, output: u64, cache_read: u64, cache_write: u64, thinking: Option<u64>) -> Figures {
        Figures {
            input: Some(input),
            output: Some(output),
            cache_read: Some(cache_read),
            cache_write: Some(cache_write),
            thinking,
            ..Figures::default()
        }
    }

    fn line(log: &str, id: u64) -> Value {
        log.lines()
            .filter_map(|line| line.strip_prefix("a>c\t"))
            .filter_map(|json| brindle_remote_protocol::serde_json::from_str::<Value>(json).ok())
            .find(|message| message["id"] == json!(id) && message["result"].get("stopReason").is_some())
            .map(|message| message["result"].clone())
            .expect("the prompt's answer")
    }

    /// Claude's answer (`claude-agent-acp-0.113.0-usage-cost.log`): each
    /// listed model's tokens as the turn's own, and one turn on the main
    /// model's row, the conversation named by the agent's name and title.
    #[test]
    fn an_answer_reports_each_models_tokens_and_one_turn() {
        const LOG: &str = include_str!("../../../tests/fixtures/acp/claude-agent-acp-0.113.0-usage-cost.log");
        let mut agent = named("@agentclientprotocol/claude-agent-acp", json!({}));
        let out = answered(&mut agent, line(LOG, 3));
        let reports = figures_reports(&out);
        let summary: Vec<(Option<&str>, Kind, &Figures)> =
            reports.iter().map(|report| (report.model.as_deref(), report.kind, counts(report))).collect();
        assert_eq!(
            summary,
            [
                (Some("claude-haiku-5-5"), Kind::Turn, &tokens(1179, 16, 0, 0, Some(0))),
                (Some("claude-sonnet-5-5"), Kind::Turn, &tokens(2, 4, 18047, 25608, Some(0))),
                (Some("claude-sonnet-5-5"), Kind::Turn, &turn()),
            ]
        );
        let first = reports[0];
        assert_eq!(
            first.conversation,
            ConversationRef {
                agent: "@agentclientprotocol/claude-agent-acp".into(),
                title: Some("Its Title".into()),
                session: "s1".into(),
            }
        );
        assert_eq!((first.profile.as_ref(), first.origin, first.scope), (None, Origin::New, Scope::Whole));
    }

    /// Antigravity's answer has no models: its tokens go under the model
    /// option's value, as the turn does.
    #[test]
    fn an_answer_without_models_counts_under_the_options_model() {
        const LOG: &str = include_str!("../../../tests/fixtures/acp/agy-1.5.17-usage-cost.log");
        let mut agent = named("Antigravity ACP Server", json!({}));
        let out = answered(&mut agent, line(LOG, 3));
        let summary: Vec<(Option<&str>, Kind, &Figures)> =
            figures_reports(&out).iter().map(|report| (report.model.as_deref(), report.kind, counts(report))).collect();
        assert_eq!(
            summary,
            [
                (Some("opt-model"), Kind::Turn, &tokens(11312, 30, 0, 0, Some(25))),
                (Some("opt-model"), Kind::Turn, &turn()),
            ]
        );
    }

    /// An answer with no usage reports the turn alone; a cancelled turn's
    /// answer is a prompt answer too.
    #[test]
    fn an_answer_without_usage_reports_only_its_turn() {
        let mut agent = named("Fake Agent", json!({}));
        let out = answered(&mut agent, json!({}));
        let reports = figures_reports(&out);
        assert_eq!(reports.len(), 1);
        assert_eq!((reports[0].kind, counts(reports[0])), (Kind::Turn, &turn()));
        let id = agent.turn("again");
        let cancelled = agent.end(id, "cancelled");
        assert_eq!(figures_reports(&cancelled).len(), 1);
    }

    /// Copilot's answers are a running total for the agent process
    /// (capture U2), its input less the cache read; none without a run.
    #[test]
    fn copilots_answer_is_a_running_total_of_its_run() {
        const LOG: &str = include_str!("../../../tests/fixtures/acp/copilot-1.0.117-usage-cost.log");
        let mut agent = named("Copilot", json!({}));
        let out = answered(&mut agent, line(LOG, 4));
        let reports = figures_reports(&out);
        assert_eq!(reports[0].kind, Kind::RunTotal(RunId(1)));
        // 33456 with 15872 read from the cache.
        assert_eq!(counts(reports[0]), &tokens(17584, 10, 15872, 0, Some(0)));
        assert_eq!((reports[1].kind, counts(reports[1])), (Kind::Turn, &turn()));
        // A session adopted from a state written before the ledger has no
        // run: its running totals can't be told apart, so only the turn.
        agent.s.usage.run = None;
        let out = answered(&mut agent, line(LOG, 5));
        let reports = figures_reports(&out);
        assert_eq!(reports.len(), 1);
        assert_eq!(counts(reports[0]), &turn());
    }

    const COST_MODELS: &str = include_str!("../../../tests/fixtures/acp/claude-cost-models-reconstructed.json");

    /// A model's row: its id, output tokens, turns, and cost in hundredths
    /// of a dollar.
    type ModelRow = (String, Option<u64>, Option<u64>, Option<u64>);

    /// The ledger's rows after the turns of `COST_MODELS`' `sequence`, the
    /// picker showing `opt-model` throughout. The conversation's own total
    /// is checked against the last cost sent.
    fn rows_after(sequence: &str) -> Vec<ModelRow> {
        use crate::usage::fold::Ledger;
        use crate::usage::query::Listing;
        use crate::usage::{Day, Span};

        let all: Value = brindle_remote_protocol::serde_json::from_str(COST_MODELS).expect("the fixture");
        let mut agent = named("@agentclientprotocol/claude-agent-acp", json!({}));
        let mut ledger = Ledger::default();
        let mut count = |out: Output| {
            for report in out.usage {
                ledger.apply(report, Day::new(20_800));
            }
        };
        let mut total = 0;
        for turn in all[sequence].as_array().expect("a sequence") {
            let id = agent.turn("hi");
            for sent in turn["updates"].as_array().expect("the updates") {
                count(agent.feed(&update(sent.clone())));
                let cost = sent["cost"]["amount"].as_f64().map(|amount| (amount * 100.).round() as u64);
                total = cost.unwrap_or(total);
            }
            let models: Vec<Value> = turn["models"]
                .as_object()
                .expect("the models")
                .iter()
                .map(|(model, output)| json!({"model": model, "token_count": {"outputTokens": output}}))
                .collect();
            count(agent.feed(&result(id, json!({"stopReason": "end_turn", "_meta": {"quota": {"model_usage": models}}}))));
        }
        const CENT: u64 = 10_000_000;
        let spent = ledger.conversation_cost("@agentclientprotocol/claude-agent-acp", "s1");
        assert_eq!(spent.iter().map(|cost| cost.nano.get()).collect::<Vec<_>>(), [total * CENT], "{sequence}'s own total");
        let rows = ledger.query(Span::default(), Listing::Totals).rows;
        rows.into_iter()
            .map(|row| {
                let cost = row.figures.cost.get("USD").map(|nano| nano / CENT);
                (row.model.unwrap_or_default(), row.figures.output, row.figures.turns, cost)
            })
            .collect()
    }

    /// `agents-billing-plan`, decision 11, the spec's "One model", "A helper
    /// model", "A model changed" and "No model named": a cost is on the row
    /// of the model that came with it, each model has what was added while
    /// it was named, and the conversation's own total is the agent's.
    #[test]
    fn a_cost_is_on_the_row_of_the_model_it_names() {
        let row = |model: &str, output, turns, cost| (model.to_owned(), output, turns, cost);
        let (opus, sonnet, haiku) = ("claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5");
        // Two costs in one turn.
        assert_eq!(rows_after("one_model"), [row(opus, Some(900), Some(1), Some(22))]);
        // The helper's part can't be told from the turn's one amount.
        assert_eq!(rows_after("helper_model"), [
            row(haiku, Some(10), None, None),
            row(opus, Some(1700), Some(2), Some(45)),
        ]);
        // 0.20, then 0.05 more in two costs, then 0.15 more.
        assert_eq!(rows_after("changed_model"), [
            row(opus, Some(1500), Some(2), Some(35)),
            row(sonnet, Some(700), Some(1), Some(5)),
        ]);
        // 0.20 and 0.10, less 0.04 and 0.11: the newest goes back first,
        // whichever model the lower total names.
        assert_eq!(rows_after("falls_after_a_change"), [
            row(opus, Some(900), Some(1), Some(15)),
            row(sonnet, Some(700), Some(1), Some(0)),
        ]);
        // None, a blank one and a number: the picker's value, as before.
        assert_eq!(rows_after("no_id"), [
            row(opus, Some(900), Some(1), Some(15)),
            row("opt-model", None, None, Some(8)),
        ]);
    }

    /// A cost that changed is the run's running total; the same again is
    /// nothing; Claude's limits are reported as sent when they change.
    #[test]
    fn a_changed_cost_and_changed_limits_are_reported() {
        let mut agent = named("@agentclientprotocol/claude-agent-acp", json!({}));
        let limits = json!({"status": "allowed", "unifiedWindows": {"five_hour": {"utilization": 0.11}}});
        let usage_update = |amount: f64, limits: &Value| {
            update(json!({"sessionUpdate": "usage_update", "used": 1, "size": 2,
                "cost": {"amount": amount, "currency": "USD"}, "_meta": {"_claude/rateLimit": limits}}))
        };
        let out = agent.feed(&usage_update(0.2337, &limits));
        let reports = figures_reports(&out);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].kind, Kind::RunTotal(RunId(1)));
        assert_eq!(reports[0].model.as_deref(), Some("opt-model"));
        assert_eq!(reports[0].reported, cost(233_700_000, Billing::Unknown));
        let sent = limits_reports(&out);
        assert_eq!(sent.len(), 1);
        assert_eq!(
            (sent[0].agent.as_str(), sent[0].source, &sent[0].value, sent[0].reported_at, sent[0].profile.as_ref()),
            ("@agentclientprotocol/claude-agent-acp", LimitSource::Claude, &limits, 0, None)
        );
        // The same cost and limits: nothing.
        assert!(agent.feed(&usage_update(0.2337, &limits)).usage.is_empty());
        // A new cost, the limits unchanged.
        let out = agent.feed(&usage_update(0.4553, &limits));
        assert_eq!(figures_reports(&out).len(), 1);
        assert!(limits_reports(&out).is_empty());
        // New limits, the cost unchanged.
        let moved = json!({"status": "allowed", "unifiedWindows": {"five_hour": {"utilization": 0.2}}});
        let out = agent.feed(&usage_update(0.4553, &moved));
        assert!(figures_reports(&out).is_empty());
        assert_eq!(limits_reports(&out).len(), 1);
    }

    /// The agent's quota (OpenSpec change `agents-quota-status`, decision
    /// 6): the conversation sent with it and the ledger told, once per
    /// change; for a process offering quota, Claude's fallback is kept in
    /// the conversation only.
    #[test]
    fn a_quota_snapshot_sets_the_conversation_and_reports_once_and_fallbacks_stay_out_of_the_ledger() {
        let mut agent = named("@agentclientprotocol/claude-agent-acp", json!({}));
        agent.s.quota_offered = true;
        let params = json!({"pools": [{"poolId": "plan", "meters": [{"meterId": "five_hour", "usedPercent": 10.6}]}]});
        let snapshot = match crate::acp::dialect::Dialect::newest().quota_snapshot(&params, 1_797_570_000) {
            crate::acp::forms::QuotaRead::Read(snapshot) => snapshot,
            crate::acp::forms::QuotaRead::Unreadable => panic!("reads"),
        };
        let out = agent.step(Input::Quota(&snapshot));
        let conversations: Vec<&brindle_transcript::Conversation> = out
            .events
            .iter()
            .filter_map(|event| {
                if let brindle_transcript::Event::Conversation { conversation } = event { Some(conversation) } else { None }
            })
            .collect();
        assert_eq!(conversations.len(), 1);
        assert_eq!(conversations[0].details.quota.as_ref(), Some(&snapshot));
        let sent = limits_reports(&out);
        assert_eq!((sent.len(), sent[0].source), (1, LimitSource::Quota));
        assert_eq!(sent[0].value, snapshot.to_value());
        // The same snapshot: nothing.
        let again = agent.step(Input::Quota(&snapshot));
        assert!(again.events.is_empty() && again.usage.is_empty(), "{:?}", again.events);
        // Claude's own limits go to the conversation, not the ledger.
        let out = agent.feed(&update(json!({"sessionUpdate": "usage_update", "used": 1, "size": 2,
            "_meta": {"_claude/rateLimit": {"status": "allowed"}}})));
        assert!(limits_reports(&out).is_empty());
        assert!(agent.s.transcript.conversation().is_some_and(|conversation| {
            conversation.details.usage.get("_meta").is_some() && conversation.details.quota.is_some()
        }));
    }

    const CODEX_ANSWER: &str = include_str!("../../../tests/fixtures/acp/codex-acp-2.16.1-quota-answer.json");

    /// A snapshot read from a fixture's `result` (or `params`) at `at`.
    fn quota_at(fixture: &str, at: u64) -> brindle_transcript::QuotaSnapshot {
        let line: Value = brindle_remote_protocol::serde_json::from_str(fixture).unwrap_or_default();
        let body = if line.get("result").is_some() { &line["result"] } else { &line["params"] };
        match crate::acp::dialect::Dialect::newest().quota_snapshot(body, at) {
            crate::acp::forms::QuotaRead::Read(snapshot) => snapshot,
            crate::acp::forms::QuotaRead::Unreadable => panic!("reads"),
        }
    }

    fn conversations(out: &Output) -> Vec<&brindle_transcript::Conversation> {
        out.events
            .iter()
            .filter_map(|event| {
                if let brindle_transcript::Event::Conversation { conversation } = event { Some(conversation) } else { None }
            })
            .collect()
    }

    /// Codex answers the greeting's `quota/status` before `session/new` is
    /// answered (JOB C's capture; review M2): the ledger is told then, and
    /// the conversation opens holding the snapshot without telling it
    /// again. The same values read `QUOTA_REFRESH` later, which the
    /// connection passes on for their time (review M1), are told again.
    #[test]
    fn a_quota_before_the_conversation_opens_is_reported_and_the_conversation_opens_holding_it() {
        const T: u64 = 1_797_570_000;
        let mut agent = Agent::new();
        agent.spawned();
        agent.s.set_usage_run(RunId(1));
        agent.feed(&result(
            1,
            json!({"protocolVersion": 1, "agentCapabilities": {"quota": {}},
                   "agentInfo": {"name": "codex-acp", "title": "Codex", "version": "2.16.1"}}),
        ));
        agent.s.quota_offered = true;
        assert!(agent.s.transcript.conversation().is_none());
        let snapshot = quota_at(CODEX_ANSWER, T);
        let out = agent.step(Input::Quota(&snapshot));
        assert!(conversations(&out).is_empty());
        let sent = limits_reports(&out);
        assert_eq!(sent.len(), 1, "{:?}", out.usage);
        assert_eq!((sent[0].source, sent[0].agent.as_str()), (LimitSource::Quota, "codex-acp"));
        assert_eq!(sent[0].value, snapshot.to_value());
        // The same again before the conversation: nothing more.
        assert!(agent.step(Input::Quota(&snapshot)).usage.is_empty());
        // `session/new` answered: the conversation holds it, and the
        // ledger isn't told twice.
        let out = agent.feed(&result(2, json!({"sessionId": "s1"})));
        assert_eq!(conversations(&out).last().and_then(|conversation| conversation.details.quota.as_ref()), Some(&snapshot));
        assert!(limits_reports(&out).is_empty(), "{:?}", out.usage);
        // Read again later, saying the same: the conversation and the
        // ledger take its time.
        let later = brindle_transcript::QuotaSnapshot {
            observed_at: T + crate::acp::quota::QUOTA_REFRESH,
            ..snapshot.clone()
        };
        let out = agent.step(Input::Quota(&later));
        assert_eq!(conversations(&out).len(), 1);
        assert_eq!(conversations(&out)[0].details.quota.as_ref().map(|quota| quota.observed_at), Some(later.observed_at));
        assert_eq!(limits_reports(&out).len(), 1);
    }

    /// A member still waiting for its process isn't greeted, so its ledger
    /// agent has no name yet (review N1): a snapshot stepped then reports
    /// nothing and is kept nowhere. The one the core hands it right after
    /// `Joined` reports once, under the name `initialize` gave.
    #[test]
    fn a_quota_before_the_member_is_greeted_reports_nothing_until_it_joins() {
        const T: u64 = 1_797_570_000;
        let snapshot = quota_at(CODEX_ANSWER, T);
        let mut agent = Agent::new();
        agent.spawned();
        assert!(agent.s.joining());
        let out = agent.step(Input::Quota(&snapshot));
        assert!(out.usage.is_empty() && out.events.is_empty(), "{:?}", out.usage);
        assert_eq!(agent.s.quota, None);
        // Greeted: the snapshot the core hands over now reports once.
        agent.feed(&result(
            1,
            json!({"protocolVersion": 1, "agentCapabilities": {"quota": {}},
                   "agentInfo": {"name": "codex-acp", "title": "Codex", "version": "2.16.1"}}),
        ));
        assert!(!agent.s.joining());
        let out = agent.step(Input::Quota(&snapshot));
        let sent = limits_reports(&out);
        assert_eq!(sent.len(), 1, "{:?}", out.usage);
        assert_eq!((sent[0].source, sent[0].agent.as_str()), (LimitSource::Quota, "codex-acp"));
        assert!(agent.step(Input::Quota(&snapshot)).usage.is_empty());
    }

    /// The agent's exit and a new process continuing the conversation keep
    /// its snapshot until the new process's first one (spec "A conversation
    /// keeps the agent's quota"): through a restart in the same session,
    /// and through one after a new core adopted the session, whose
    /// process's snapshot was memory only, so only the log's conversation
    /// holds it (decision 8).
    #[test]
    fn a_new_agent_process_continuing_the_conversation_keeps_its_quota_until_its_first_snapshot() {
        const T: u64 = 1_797_570_000;
        let snapshot = quota_at(CODEX_ANSWER, T);
        let quota_of = |agent: &Agent| agent.s.transcript.conversation().and_then(|conversation| conversation.details.quota.clone());
        for adopted in [false, true] {
            let mut agent = Agent::ready_offering(both());
            agent.step(Input::Quota(&snapshot));
            agent.exit();
            assert_eq!(quota_of(&agent).as_ref(), Some(&snapshot), "kept through the exit");
            if adopted {
                // As `acp::checkpoint::state` restores it.
                agent.s.quota = None;
            }
            // Started again, continuing by load.
            let id = agent.restart();
            agent.feed(&initialized(id, load_only()));
            let load = agent.load_id();
            agent.feed(&result(load, json!(null)));
            assert!(matches!(agent.s.phase(), Phase::Ready { .. }));
            assert_eq!(quota_of(&agent).as_ref(), Some(&snapshot), "kept through the continue (adopted: {adopted})");
            let newer = quota_at(CODEX_ANSWER, T + 60);
            let newer = brindle_transcript::QuotaSnapshot { pools: newer.pools[..1].to_vec(), ..newer };
            agent.step(Input::Quota(&newer));
            assert_eq!(quota_of(&agent).as_ref(), Some(&newer), "replaced by the new process's first (adopted: {adopted})");
        }
    }

    /// A load's replayed usage is an earlier process's: not reported.
    #[test]
    fn a_load_replay_reports_nothing() {
        let mut agent = Agent::muted_load();
        agent.s.set_usage_run(RunId(2));
        let out = agent.feed(&update(json!({"sessionUpdate": "usage_update", "used": 1, "size": 2,
            "cost": {"amount": 9.0, "currency": "USD"}})));
        assert!(out.usage.is_empty(), "{:?}", out.usage);
    }

    fn object(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => Map::new(),
        }
    }

    /// Codex's rollout total (capture C1's last record) is the
    /// conversation's, its input less the cached input, on the rollout's
    /// model (capture U4); its limits as read. The same read again is
    /// nothing.
    #[test]
    fn codexs_rollout_total_and_limits_are_reported() {
        let mut agent = named("@agentclientprotocol/codex-acp", json!({}));
        let entry = object(json!({
            "rate_limits": {"limit_id": "codex", "primary": {"used_percent": 9.0}},
            "timestamp": "2026-12-11T14:23:10.029Z",
            "total_token_usage": {"input_tokens": 42861, "cached_input_tokens": 36096, "cache_write_input_tokens": 0,
                "output_tokens": 25, "reasoning_output_tokens": 8, "total_tokens": 42886},
            "model": "gpt-6-luna"
        }));
        let read = |agent: &mut Agent, value: Map<String, Value>| {
            agent.step(Input::Files { source: Source::Codex, session: "s1", value })
        };
        let out = read(&mut agent, entry.clone());
        let reports = figures_reports(&out);
        assert_eq!(reports.len(), 1);
        assert_eq!(
            (reports[0].model.as_deref(), reports[0].kind, counts(reports[0])),
            (Some("gpt-6-luna"), Kind::ConversationTotal, &tokens(6765, 25, 36096, 0, Some(8)))
        );
        let limits = limits_reports(&out);
        assert_eq!((limits.len(), limits[0].source), (1, LimitSource::Codex));
        assert_eq!(limits[0].value, entry["rate_limits"]);
        assert!(read(&mut agent, entry.clone()).usage.is_empty());
        // Only the time moved: nothing for the ledger.
        let mut later = entry.clone();
        later.insert("timestamp".into(), json!("later"));
        assert!(read(&mut agent, later).usage.is_empty());
    }

    /// Copilot's sums are its records: requests, credits, premium
    /// requests in thousandths, and tokens (capture P1's three records),
    /// on the newest record's model.
    #[test]
    fn copilots_sums_are_reported_as_records() {
        let mut agent = named("Copilot", json!({}));
        let entry = object(json!({
            "credits_nano": 230_286_000_u64, "cost": 3.0, "records": 3, "status": "complete",
            "timestamp": "2026-12-11T14:40:41.988Z",
            "tokens": {"input": 54_288, "output": 15, "cache_read": 34_816, "cache_write": 0, "thinking": 0},
            "model": "mai-code-2-flash"
        }));
        let out = agent.step(Input::Files { source: Source::Copilot, session: "s1", value: entry });
        let reports = figures_reports(&out);
        assert_eq!(reports.len(), 1);
        let mut expected = tokens(19_472, 15, 34_816, 0, Some(0));
        expected.requests = Some(3);
        expected.credits_nano = Some(230_286_000);
        expected.premium_milli = Some(3000);
        assert_eq!(
            (reports[0].model.as_deref(), reports[0].kind, counts(reports[0])),
            (Some("mai-code-2-flash"), Kind::Records, &expected)
        );
        assert!(limits_reports(&out).is_empty());
    }

    /// Claude's transcript sums (capture U1's, and a second model beside
    /// them) are records of each model alone: one report per model whose
    /// sums changed, its requests and tokens, both cache writes as one.
    #[test]
    fn claudes_sums_are_reported_per_model_as_records() {
        let mut agent = named("@agentclientprotocol/claude-agent-acp", json!({}));
        let opus = json!({"requests": 4, "input": 12, "output": 168, "cache_read": 120_384, "cache_write_5m": 0,
            "cache_write_1h": 74_157, "thinking": 0, "web_search": 0, "web_fetch": 0});
        let haiku = json!({"requests": 1, "input": 1179, "output": 16});
        let entry = |models: Value| object(json!({"requests": 5, "models": models, "timestamp": "2026-12-13T16:35:58.588Z"}));
        let read = |agent: &mut Agent, value: Map<String, Value>| {
            agent.step(Input::Files { source: Source::Claude, session: "s1", value })
        };
        let out = read(&mut agent, entry(json!({"claude-opus-5-5": opus, "claude-haiku-5-5": haiku})));
        let reports = figures_reports(&out);
        let mut expected_opus = tokens(12, 168, 120_384, 74_157, Some(0));
        expected_opus.requests = Some(4);
        let expected_haiku = Figures {
            input: Some(1179),
            output: Some(16),
            requests: Some(1),
            ..Figures::default()
        };
        let summary: Vec<(Option<&str>, Scope, Kind, &Figures)> =
            reports.iter().map(|report| (report.model.as_deref(), report.scope, report.kind, counts(report))).collect();
        assert_eq!(
            summary,
            [
                (Some("claude-opus-5-5"), Scope::ThisModel, Kind::Records, &expected_opus),
                (Some("claude-haiku-5-5"), Scope::ThisModel, Kind::Records, &expected_haiku),
            ]
        );
        // One model's sums moved: only its report.
        let moved = json!({"requests": 2, "input": 1200, "output": 20});
        let out = read(&mut agent, entry(json!({"claude-opus-5-5": opus, "claude-haiku-5-5": moved})));
        let reports = figures_reports(&out);
        assert_eq!(reports.len(), 1);
        assert_eq!((reports[0].model.as_deref(), counts(reports[0]).requests), (Some("claude-haiku-5-5"), Some(2)));
        // Only the time moved: nothing.
        let mut later = entry(json!({"claude-opus-5-5": opus, "claude-haiku-5-5": moved}));
        later.insert("timestamp".into(), json!("later"));
        assert!(read(&mut agent, later).usage.is_empty());
    }

    /// How the session came to run its conversation: new, continued by
    /// resume or load, and new again after a clear.
    #[test]
    fn the_origin_follows_how_the_session_became_ready() {
        assert_eq!(named("Fake Agent", json!({})).s.usage.origin, Origin::New);
        let mut agent = Agent::ended();
        let init = agent.restart();
        agent.feed(&initialized(init, resume_only()));
        let resume = agent.last("session/resume")["id"].as_u64().expect("an id");
        agent.feed(&result(resume, json!({})));
        assert_eq!(agent.s.usage.origin, Origin::Continued);
        let out = answered(&mut agent, json!({}));
        assert_eq!(figures_reports(&out)[0].origin, Origin::Continued);
        assert_eq!(agent.cmd(Command::Clear).reply, Some(Ok(())));
        assert_eq!(agent.s.usage.origin, Origin::New);
        assert_eq!(Agent::muted_load().s.usage.origin, Origin::Continued);
        assert_eq!(Agent::shown_load().s.usage.origin, Origin::Continued);
    }
}
