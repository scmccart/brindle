//! How an agent is paid for (OpenSpec change `agents-billing-plan`, its
//! design decisions 1–3 and 6): the login its process last reported, what
//! that makes a cost ([`Billing`]), and a conversation's total cost by how
//! it was paid for ([`SpentCost`]), as a conversation's
//! [`SessionDetails`](crate::SessionDetails) carries them.
//!
//! A [`Login`] has no field for the account behind it: its email, its
//! organization and its user's name are dropped where the agent's message
//! is read, and have nowhere to go here.

use serde::{Deserialize, Serialize};

use crate::quota::Nano;

/// What pays for an agent's turns, as the agent names its active login.
/// Open on the wire: a kind this build doesn't know is kept as sent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum AccountKind {
    /// A subscription account (Claude Max, ChatGPT Plus).
    Subscription,
    /// A provider's API key, billed per use.
    ApiKey,
    /// Another cloud's account (Bedrock, Vertex, Azure), billed per use.
    External,
    /// A gateway in front of the provider, billed per use.
    Gateway,
    /// Logged out.
    None,
    /// The agent didn't say.
    #[default]
    Unstated,
    /// A kind this build doesn't know, as sent.
    Other(String),
}

impl AccountKind {
    pub fn as_str(&self) -> &str {
        match self {
            AccountKind::Subscription => "subscription",
            AccountKind::ApiKey => "api_key",
            AccountKind::External => "external",
            AccountKind::Gateway => "gateway",
            AccountKind::None => "none",
            AccountKind::Unstated => "unstated",
            AccountKind::Other(text) => text,
        }
    }
}

impl From<String> for AccountKind {
    fn from(text: String) -> Self {
        match text.as_str() {
            "subscription" => AccountKind::Subscription,
            "api_key" => AccountKind::ApiKey,
            "external" => AccountKind::External,
            "gateway" => AccountKind::Gateway,
            "none" => AccountKind::None,
            "unstated" => AccountKind::Unstated,
            _ => AccountKind::Other(text),
        }
    }
}

impl From<AccountKind> for String {
    fn from(kind: AccountKind) -> Self {
        kind.as_str().to_string()
    }
}

/// An agent process's login as it last reported it: what pays for it, the
/// plan as the agent sent it (`max`), and the label the agent shows for it
/// (`Claude Max`, `Anthropic API key`). Nothing else of the account.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Login {
    pub kind: AccountKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl Login {
    /// The login held once this one is read over `kept`: this one, unless
    /// it names no kind and no label but the kept one's. Codex says its
    /// login twice, the second time without its kind and plan, which is
    /// the same login and not an unknown one.
    pub fn after(self, kept: Option<&Login>) -> Login {
        match kept {
            Some(kept) if self.kind == AccountKind::Unstated && (self.label.is_none() || self.label == kept.label) => {
                kept.clone()
            }
            Some(_) | None => self,
        }
    }
}

/// How a cost was paid for when the agent reported it. Amounts of
/// different kinds are never added together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Billing {
    /// Billed per use; the amount is the agent's own estimate of it.
    Billed,
    /// Under a subscription; the amount is what the use would cost at list
    /// prices.
    Subscription,
    /// Neither the agent nor the profile said.
    Unknown,
}

/// A conversation's total cost paid for one way in one currency, as its
/// host's usage ledger counts it, every agent process of the conversation
/// included.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpentCost {
    pub billing: Billing,
    /// The currency's code as the agent sent it (`USD`).
    pub currency: String,
    pub nano: Nano,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn login(kind: AccountKind, plan: Option<&str>, label: Option<&str>) -> Login {
        Login { kind, plan: plan.map(str::to_owned), label: label.map(str::to_owned) }
    }

    #[test]
    fn a_login_has_a_kind_a_plan_and_a_label_and_no_other_field() {
        let full = login(AccountKind::Subscription, Some("max"), Some("Claude Max"));
        assert_eq!(
            serde_json::to_value(&full).unwrap(),
            json!({"kind": "subscription", "plan": "max", "label": "Claude Max"})
        );
        // What an account may carry is read past, not kept.
        let more = json!({"kind": "api_key", "email": "user@example.invalid", "organization": "Example Org", "name": "A User"});
        let read: Login = serde_json::from_value(more).unwrap();
        assert_eq!(serde_json::to_value(&read).unwrap(), json!({"kind": "api_key"}));
    }

    #[test]
    fn every_account_kind_round_trips_and_one_not_known_is_kept() {
        let kinds = [
            AccountKind::Subscription,
            AccountKind::ApiKey,
            AccountKind::External,
            AccountKind::Gateway,
            AccountKind::None,
            AccountKind::Unstated,
            AccountKind::Other("device".into()),
        ];
        for kind in kinds {
            let value = serde_json::to_value(&kind).unwrap();
            assert_eq!(value, json!(kind.as_str()));
            assert_eq!(serde_json::from_value::<AccountKind>(value).unwrap(), kind);
        }
    }

    /// Spec "A login said again without its kind".
    #[test]
    fn a_login_said_again_without_its_kind_keeps_the_kept_one() {
        let kept = login(AccountKind::Subscription, Some("free"), Some("ChatGPT Free"));
        let again = login(AccountKind::Unstated, None, Some("ChatGPT Free"));
        assert_eq!(again.clone().after(Some(&kept)), kept);
        assert_eq!(Login::default().after(Some(&kept)), kept, "one that says nothing");
        // Another label, or any kind, is another login.
        let other = login(AccountKind::Unstated, None, Some("ChatGPT Plan"));
        assert_eq!(other.clone().after(Some(&kept)), other);
        let out = login(AccountKind::None, None, None);
        assert_eq!(out.clone().after(Some(&kept)), out);
        let key = login(AccountKind::ApiKey, None, Some("ChatGPT Free"));
        assert_eq!(key.clone().after(Some(&kept)), key);
        assert_eq!(again.clone().after(None), again);
    }

    #[test]
    fn a_spent_cost_reads_as_its_billing_currency_and_nanos() {
        let cost = SpentCost { billing: Billing::Billed, currency: "USD".into(), nano: Nano::new(420_000_000) };
        let value = json!({"billing": "billed", "currency": "USD", "nano": 420_000_000});
        assert_eq!(serde_json::to_value(&cost).unwrap(), value);
        assert_eq!(serde_json::from_value::<SpentCost>(value).unwrap(), cost);
        assert!(serde_json::from_value::<Billing>(json!("gift")).is_err());
    }
}
