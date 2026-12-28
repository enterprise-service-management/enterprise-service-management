//! Catalogue request forms: field definitions and validation of submitted data (spec §6.1).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::rules::{Condition, all_hold};

/// The kind of value a field accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    /// One line of text.
    Text,
    /// Several lines of text.
    Textarea,
    /// A number.
    Number,
    /// A calendar date, `YYYY-MM-DD`.
    Date,
    /// Yes or no.
    Boolean,
    /// One of `options`.
    Select,
    /// An email address.
    Email,
}

/// One field of a request form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Field {
    /// The key the value is stored under.
    pub key: String,
    /// What the requester reads.
    pub label: String,
    /// What it accepts.
    pub kind: FieldKind,
    /// Whether it must be given.
    #[serde(default)]
    pub required: bool,
    /// The choices of a `select`.
    #[serde(default)]
    pub options: Vec<String>,
    /// The field is asked only when all of these hold; otherwise it takes no value.
    #[serde(default)]
    pub when: Vec<Condition>,
}

/// A problem with one field: its key and what is wrong.
pub type Problem = (String, String);

/// Checks a form definition: keys present and unique, a `select` with options.
#[must_use]
pub fn check_definition(fields: &[Field]) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for field in fields {
        if field.key.trim().is_empty() || field.label.trim().is_empty() {
            problems.push((field.key.clone(), "key and label are required".into()));
        }
        if !seen.insert(&field.key) {
            problems.push((field.key.clone(), "duplicate key".into()));
        }
        if field.kind == FieldKind::Select && field.options.is_empty() {
            problems.push((field.key.clone(), "a select needs options".into()));
        }
    }
    problems
}

/// Validates submitted data against a form. Every problem is reported at once.
#[must_use]
pub fn validate(fields: &[Field], data: &Map<String, Value>) -> Vec<Problem> {
    let mut problems = Vec::new();
    for key in data.keys() {
        if !fields.iter().any(|f| &f.key == key) {
            problems.push((key.clone(), "not a field of this form".into()));
        }
    }
    for field in fields {
        let value = data.get(&field.key);
        if !all_hold(&field.when, data) {
            if value.is_some_and(|v| !v.is_null()) {
                problems.push((field.key.clone(), "does not apply".into()));
            }
            continue;
        }
        let blank = match value {
            None | Some(Value::Null) => true,
            Some(Value::String(s)) => s.trim().is_empty(),
            _ => false,
        };
        if blank {
            if field.required {
                problems.push((field.key.clone(), "is required".into()));
            }
            continue;
        }
        let Some(value) = value else { continue };
        let ok = match field.kind {
            FieldKind::Text | FieldKind::Textarea => value.is_string(),
            FieldKind::Number => value.is_number(),
            FieldKind::Boolean => value.is_boolean(),
            FieldKind::Date => value
                .as_str()
                .is_some_and(|s| s.parse::<jiff::civil::Date>().is_ok()),
            FieldKind::Select => value
                .as_str()
                .is_some_and(|s| field.options.iter().any(|o| o == s)),
            FieldKind::Email => value.as_str().is_some_and(is_email),
        };
        if !ok {
            problems.push((field.key.clone(), "is not a valid value".into()));
        }
    }
    problems
}

/// A deliberately loose check: something, `@`, something with a dot, no spaces.
#[must_use]
pub fn is_email(text: &str) -> bool {
    text.split_once('@').is_some_and(|(local, domain)| {
        !local.is_empty()
            && domain.contains('.')
            && !domain.contains('@')
            && !text.contains(char::is_whitespace)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fields() -> Vec<Field> {
        serde_json::from_value(json!([
            {"key":"start","label":"Start date","kind":"date","required":true},
            {"key":"laptop","label":"Laptop","kind":"select","options":["mac","linux"]},
        ]))
        .unwrap()
    }

    #[test]
    fn reports_every_problem_at_once() {
        let data = json!({"laptop":"windows","extra":1});
        let problems = validate(&fields(), data.as_object().unwrap());
        let keys: Vec<_> = problems.iter().map(|p| p.0.as_str()).collect();
        assert_eq!(keys, ["extra", "start", "laptop"]);
    }

    #[test]
    fn accepts_good_data_and_refuses_an_impossible_date() {
        let good = json!({"start":"2027-02-28","laptop":"mac"});
        assert!(validate(&fields(), good.as_object().unwrap()).is_empty());
        let bad = json!({"start":"2027-02-30"});
        assert_eq!(validate(&fields(), bad.as_object().unwrap()).len(), 1);
    }

    #[test]
    fn a_conditional_field_is_asked_only_when_its_condition_holds() {
        let fields: Vec<Field> = serde_json::from_value(json!([
            {"key":"drives","label":"Drives","kind":"boolean"},
            {"key":"reg","label":"Registration","kind":"text","required":true,
             "when":[{"field":"drives","op":"eq","value":true}]},
        ]))
        .unwrap();
        let check = |v: serde_json::Value| validate(&fields, v.as_object().unwrap()).len();
        assert_eq!(check(json!({"drives":false})), 0);
        assert_eq!(check(json!({"drives":false,"reg":"AB1"})), 1);
        assert_eq!(check(json!({"drives":true})), 1);
        assert_eq!(check(json!({"drives":true,"reg":"AB1"})), 0);
    }

    #[test]
    fn definition_checks() {
        let mut f = fields();
        f.push(f[0].clone());
        f[1].options.clear();
        assert_eq!(check_definition(&f).len(), 2);
    }
}
