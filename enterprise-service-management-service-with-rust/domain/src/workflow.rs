//! Workflow definitions: steps across departments, with dependencies, conditions and approvals (spec §6.4).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::rules::{Condition, all_hold};

/// What a step asks of its department.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    /// Do something.
    #[default]
    Work,
    /// Approve or reject.
    Approval,
}

/// One step of a workflow.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// Unique within the workflow.
    pub key: String,
    /// What is to be done.
    pub title: String,
    /// The key of the department that does it.
    pub department: String,
    /// Work or approval.
    #[serde(default)]
    pub kind: StepKind,
    /// Optional subject id for an individual approval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approver: Option<String>,
    /// Optional list of eligible approver subject ids for a pool or quorum approval.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub approvers: Vec<String>,
    /// Number of distinct approvals required to complete an approval step (defaults to 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quorum: Option<u32>,
    /// Steps that must finish first.
    #[serde(default)]
    pub depends_on: Vec<String>,
    /// The step is skipped unless all of these hold for the request.
    #[serde(default)]
    pub when: Vec<Condition>,
    /// Hours after becoming ready by which it is due.
    #[serde(default)]
    pub due_hours: Option<u32>,
}

/// Where a step of one case is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    /// Waiting on a dependency.
    Pending,
    /// Can be done now.
    Ready,
    /// Finished.
    Done,
    /// An approval refused.
    Rejected,
    /// Its condition did not hold, or the case was refused first.
    Skipped,
}

impl StepState {
    /// The stored spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Ready => "ready",
            Self::Done => "done",
            Self::Rejected => "rejected",
            Self::Skipped => "skipped",
        }
    }
}

/// The largest workflow accepted.
pub const MAX_STEPS: usize = 100;

/// A subject id used for a named approval or its deputy.
#[must_use]
pub fn valid_subject(id: &str) -> bool {
    !id.is_empty()
        && id.trim() == id
        && id.chars().count() <= 200
        && !id.chars().any(char::is_control)
}

/// Every problem with a definition: none means it can be published.
#[must_use]
pub fn check(steps: &[Step]) -> Vec<String> {
    let mut problems = Vec::new();
    if steps.is_empty() {
        problems.push("a workflow needs at least one step".into());
    }
    if steps.len() > MAX_STEPS {
        problems.push(format!("at most {MAX_STEPS} steps"));
        return problems;
    }
    let mut keys = BTreeSet::new();
    for step in steps {
        if step.key.trim().is_empty() || step.title.trim().is_empty() {
            problems.push(format!("step '{}' needs a key and a title", step.key));
        }
        if let Some(id) = &step.approver
            && (step.kind != StepKind::Approval || !valid_subject(id))
        {
            problems.push(format!(
                "step '{}' needs an approval and a valid approver id",
                step.key
            ));
        }
        if !step.approvers.is_empty() {
            if step.kind != StepKind::Approval {
                problems.push(format!(
                    "step '{}' can set approvers only on an approval step",
                    step.key
                ));
            }
            if step.approver.is_some() {
                problems.push(format!(
                    "step '{}' cannot set both approver and approvers",
                    step.key
                ));
            }
            let mut seen = BTreeSet::new();
            for id in &step.approvers {
                if !valid_subject(id) || !seen.insert(id.as_str()) {
                    problems.push(format!(
                        "step '{}' has an invalid or duplicate approver '{id}'",
                        step.key
                    ));
                }
            }
        }
        if let Some(q) = step.quorum {
            if step.kind != StepKind::Approval {
                problems.push(format!(
                    "step '{}' can set quorum only on an approval step",
                    step.key
                ));
            } else if q == 0 {
                problems.push(format!("step '{}' quorum must be at least 1", step.key));
            } else if q > 1 && step.approver.is_some() {
                problems.push(format!(
                    "step '{}' cannot require quorum > 1 with a single named approver",
                    step.key
                ));
            } else if !step.approvers.is_empty() && (q as usize) > step.approvers.len() {
                problems.push(format!(
                    "step '{}' quorum ({q}) exceeds approvers count ({})",
                    step.key,
                    step.approvers.len()
                ));
            }
        }
        if !keys.insert(step.key.as_str()) {
            problems.push(format!("duplicate step '{}'", step.key));
        }
    }
    for step in steps {
        for dep in &step.depends_on {
            if !keys.contains(dep.as_str()) {
                problems.push(format!("step '{}' depends on unknown '{dep}'", step.key));
            }
        }
    }
    if problems.is_empty() && has_cycle(steps) {
        problems.push("steps depend on each other in a circle".into());
    }
    problems
}

fn has_cycle(steps: &[Step]) -> bool {
    // Kahn's algorithm: whatever cannot be ordered is on a cycle.
    let mut done: BTreeSet<&str> = BTreeSet::new();
    loop {
        let before = done.len();
        for step in steps {
            if step.depends_on.iter().all(|d| done.contains(d.as_str())) {
                done.insert(&step.key);
            }
        }
        if done.len() == before {
            return done.len() != steps.len();
        }
    }
}

/// The states of a new case's steps, in the order of `steps`.
#[must_use]
pub fn start(steps: &[Step], data: &Map<String, Value>) -> Vec<StepState> {
    let mut states: BTreeMap<&str, StepState> = steps
        .iter()
        .map(|s| {
            let state = if all_hold(&s.when, data) {
                StepState::Pending
            } else {
                StepState::Skipped
            };
            (s.key.as_str(), state)
        })
        .collect();
    release(steps, &mut states);
    steps.iter().map(|s| states[s.key.as_str()]).collect()
}

/// Makes ready every pending step whose dependencies are all done or skipped.
pub fn release<'a>(steps: &'a [Step], states: &mut BTreeMap<&'a str, StepState>) {
    let ready: Vec<&str> = steps
        .iter()
        .filter(|s| states.get(s.key.as_str()) == Some(&StepState::Pending))
        .filter(|s| {
            s.depends_on.iter().all(|d| {
                matches!(
                    states.get(d.as_str()),
                    Some(StepState::Done | StepState::Skipped)
                )
            })
        })
        .map(|s| s.key.as_str())
        .collect();
    for key in ready {
        states.insert(key, StepState::Ready);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn onboarding() -> Vec<Step> {
        serde_json::from_value(json!([
            {"key":"approve","title":"Approve","department":"hr","kind":"approval"},
            {"key":"account","title":"Account","department":"it","depends_on":["approve"]},
            {"key":"car","title":"Parking","department":"facilities","depends_on":["approve"],
             "when":[{"field":"drives","op":"eq","value":true}]},
            {"key":"induct","title":"Induction","department":"hr","depends_on":["account","car"]},
        ]))
        .unwrap()
    }

    #[test]
    fn only_approvals_can_name_a_valid_subject() {
        let mut steps = onboarding();
        steps[0].approver = Some("lead".into());
        assert!(check(&steps).is_empty());
        steps[1].approver = Some("lead".into());
        assert_eq!(check(&steps).len(), 1);
        for id in ["", " lead", "lead ", "a\nb", &"x".repeat(201)] {
            assert!(!valid_subject(id));
        }
    }

    #[test]
    fn quorum_and_approver_pools_are_validated() {
        let mut steps = onboarding();
        steps[0].approvers = vec!["alice".into(), "bob".into(), "carol".into()];
        steps[0].quorum = Some(2);
        assert!(check(&steps).is_empty());

        let mut too_high = steps.clone();
        too_high[0].quorum = Some(4);
        assert!(!check(&too_high).is_empty());

        let mut zero = steps.clone();
        zero[0].quorum = Some(0);
        assert!(!check(&zero).is_empty());

        let mut on_work = onboarding();
        on_work[1].quorum = Some(2);
        assert!(!check(&on_work).is_empty());

        let mut both = steps.clone();
        both[0].approver = Some("alice".into());
        assert!(!check(&both).is_empty());
    }

    #[test]
    fn only_the_approval_is_ready_and_a_false_condition_skips() {
        use StepState::{Pending, Ready, Skipped};
        let data = json!({"drives":false});
        let states = start(&onboarding(), data.as_object().unwrap());
        assert_eq!(states, [Ready, Pending, Skipped, Pending]);
    }

    #[test]
    fn a_skipped_dependency_does_not_block() {
        let steps = onboarding();
        let mut states: BTreeMap<&str, StepState> = [
            ("approve", StepState::Done),
            ("account", StepState::Done),
            ("car", StepState::Skipped),
            ("induct", StepState::Pending),
        ]
        .into();
        release(&steps, &mut states);
        assert_eq!(states["induct"], StepState::Ready);
    }

    #[test]
    fn refuses_cycles_unknown_dependencies_and_duplicates() {
        assert!(check(&onboarding()).is_empty());
        let mut s = onboarding();
        s[0].depends_on = vec!["induct".into()];
        assert_eq!(check(&s), ["steps depend on each other in a circle"]);
        s[0].depends_on = vec!["nope".into()];
        assert_eq!(check(&s).len(), 1);
        s = onboarding();
        s.push(s[0].clone());
        assert!(!check(&s).is_empty());
        assert!(!check(&[]).is_empty());
    }
}
