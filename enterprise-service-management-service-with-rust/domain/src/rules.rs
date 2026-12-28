//! Conditions over form data, and routing rules built from them (spec §6.3).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::case::Priority;

/// How a field is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operator {
    /// Equal.
    Eq,
    /// Not equal, including absent.
    Ne,
    /// Numerically greater.
    Gt,
    /// Numerically less.
    Lt,
    /// A string holding the value, without regard to case.
    Contains,
}

/// One test of one field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    /// The form field read.
    pub field: String,
    /// The comparison.
    pub op: Operator,
    /// What it is compared with.
    pub value: Value,
}

impl Condition {
    /// Whether `data` satisfies this condition. An absent field satisfies only `ne`.
    #[must_use]
    pub fn holds(&self, data: &Map<String, Value>) -> bool {
        let actual = data.get(&self.field);
        match self.op {
            Operator::Eq => actual == Some(&self.value),
            Operator::Ne => actual != Some(&self.value),
            Operator::Gt | Operator::Lt => {
                match (actual.and_then(Value::as_f64), self.value.as_f64()) {
                    (Some(a), Some(b)) if self.op == Operator::Gt => a > b,
                    (Some(a), Some(b)) => a < b,
                    _ => false,
                }
            }
            Operator::Contains => match (actual.and_then(Value::as_str), self.value.as_str()) {
                (Some(a), Some(b)) => a.to_lowercase().contains(&b.to_lowercase()),
                _ => false,
            },
        }
    }
}

/// Whether every condition holds; true for none.
#[must_use]
pub fn all_hold(conditions: &[Condition], data: &Map<String, Value>) -> bool {
    conditions.iter().all(|c| c.holds(data))
}

/// Where a matching request goes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoutingRule {
    /// All must hold.
    #[serde(default)]
    pub when: Vec<Condition>,
    /// The queue to use, if the rule sets one.
    #[serde(default)]
    pub queue: Option<String>,
    /// The priority to use, if the rule sets one.
    #[serde(default)]
    pub priority: Option<Priority>,
}

/// The queue and priority for `data`: the first matching rule wins, over the defaults.
#[must_use]
pub fn route(
    rules: &[RoutingRule],
    data: &Map<String, Value>,
    queue: &str,
    priority: Priority,
) -> (String, Priority) {
    let rule = rules.iter().find(|r| all_hold(&r.when, data));
    (
        rule.and_then(|r| r.queue.clone())
            .unwrap_or_else(|| queue.to_string()),
        rule.and_then(|r| r.priority).unwrap_or(priority),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn first_match_wins_and_defaults_apply() {
        let rules: Vec<RoutingRule> = serde_json::from_value(json!([
            {"when":[{"field":"amount","op":"gt","value":1000}],"queue":"senior","priority":"high"},
            {"when":[{"field":"text","op":"contains","value":"URGENT"}],"priority":"urgent"},
        ]))
        .unwrap();
        let data = |v: Value| v.as_object().unwrap().clone();
        let d = data(json!({"amount":2000,"text":"urgent"}));
        assert_eq!(
            route(&rules, &d, "q", Priority::Normal),
            ("senior".into(), Priority::High)
        );
        let d = data(json!({"text":"it is urgent"}));
        assert_eq!(
            route(&rules, &d, "q", Priority::Normal),
            ("q".into(), Priority::Urgent)
        );
        assert_eq!(
            route(&rules, &data(json!({})), "q", Priority::Low),
            ("q".into(), Priority::Low)
        );
    }
}
