//! Built-in department starter packs and shared-services ESM templates.
//!
//! Each pack bundles department definitions, validated workflows, catalogue items
//! and default business-hour SLA policies so administrators can bootstrap IT,
//! HR (Starter/Mover/Leaver), Facilities & Estates, Finance and Legal/FOI without
//! manual consultancy setup.

use serde::Serialize;

use crate::{
    case::Priority,
    form::{Field, FieldKind},
    sla::Calendar,
    workflow::{Step, StepKind},
};

/// A department ensured by a starter pack.
#[derive(Debug, Clone, Serialize)]
pub struct PackDepartment {
    /// Department key (e.g. `"hr"`).
    pub key: &'static str,
    /// Human-readable department name.
    pub name: &'static str,
    /// Whether cases in this department are restricted to department members.
    pub restricted: bool,
}

/// A workflow template bundled in a starter pack.
#[derive(Debug, Clone, Serialize)]
pub struct PackWorkflow {
    /// Stable workflow key.
    pub key: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Ordered DAG steps.
    pub steps: Vec<Step>,
}

/// A catalogue item template bundled in a starter pack.
#[derive(Debug, Clone, Serialize)]
pub struct PackCatalogueItem {
    /// Stable catalogue key.
    pub key: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Owning department key.
    pub department: &'static str,
    /// Description shown on the portal.
    pub description: &'static str,
    /// Case kind (`request`, `incident`, `problem`, `change`).
    pub kind: &'static str,
    /// Default priority.
    pub priority: Priority,
    /// Optional workflow key triggered on submission.
    pub workflow_key: Option<&'static str>,
    /// Structured form fields.
    pub form: Vec<Field>,
}

/// A default SLA policy bundled in a starter pack.
#[derive(Debug, Clone, Serialize)]
pub struct PackSla {
    /// Department key.
    pub department: &'static str,
    /// Priority tier.
    pub priority: Priority,
    /// Target response minutes.
    pub response_minutes: i32,
    /// Target resolution minutes.
    pub resolve_minutes: i32,
    /// Warning threshold percent.
    pub warn_percent: i32,
    /// Optional business-hours calendar.
    pub calendar: Option<Calendar>,
}

/// A complete department starter pack.
#[derive(Debug, Clone, Serialize)]
pub struct StarterPack {
    /// Stable pack key (`it`, `hr`, `facilities`, `finance`, `legal`).
    pub key: &'static str,
    /// Human-readable pack title.
    pub name: &'static str,
    /// Short explanation of what the pack installs.
    pub description: &'static str,
    /// Primary department key.
    pub department: &'static str,
    /// Whether the primary department is restricted.
    pub restricted: bool,
    /// Departments ensured when installing the pack.
    pub departments: Vec<PackDepartment>,
    /// Workflows installed if absent.
    pub workflows: Vec<PackWorkflow>,
    /// Catalogue items installed if absent.
    pub catalogue: Vec<PackCatalogueItem>,
    /// Default SLA policies installed if absent.
    pub sla_policies: Vec<PackSla>,
}

fn field(key: &str, label: &str, kind: FieldKind, required: bool) -> Field {
    Field {
        key: key.into(),
        label: label.into(),
        kind,
        required,
        options: Vec::new(),
        when: Vec::new(),
    }
}

fn step(
    key: &str,
    title: &str,
    department: &str,
    kind: StepKind,
    depends_on: &[&str],
    due_hours: Option<u32>,
) -> Step {
    Step {
        key: key.into(),
        title: title.into(),
        department: department.into(),
        kind,
        approver: None,
        approvers: Vec::new(),
        quorum: None,
        depends_on: depends_on.iter().map(|s| (*s).into()).collect(),
        when: Vec::new(),
        due_hours,
    }
}

fn work_calendar() -> Calendar {
    Calendar {
        time_zone: "UTC".into(),
        start_hour: 9,
        end_hour: 17,
        holidays: std::collections::BTreeSet::new(),
    }
}

/// All built-in department starter packs.
#[must_use]
pub fn all() -> Vec<StarterPack> {
    vec![
        it_pack(),
        hr_pack(),
        facilities_pack(),
        finance_pack(),
        legal_pack(),
    ]
}

/// Look up one built-in starter pack by key.
#[must_use]
pub fn find(key: &str) -> Option<StarterPack> {
    all().into_iter().find(|p| p.key == key)
}

#[allow(clippy::too_many_lines)] // Static template data for the IT starter pack.
fn it_pack() -> StarterPack {
    StarterPack {
        key: "it",
        name: "IT Service Desk",
        description: "Incidents, identity & access provisioning, and standard IT changes.",
        department: "it",
        restricted: false,
        departments: vec![PackDepartment {
            key: "it",
            name: "IT",
            restricted: false,
        }],
        workflows: vec![PackWorkflow {
            key: "it-access",
            name: "Identity & access provisioning",
            steps: vec![
                step(
                    "approve",
                    "Approve access scope",
                    "it",
                    StepKind::Approval,
                    &[],
                    Some(8),
                ),
                step(
                    "provision",
                    "Provision account and role",
                    "it",
                    StepKind::Work,
                    &["approve"],
                    Some(16),
                ),
            ],
        }],
        catalogue: vec![
            PackCatalogueItem {
                key: "it-incident",
                name: "Report an IT incident",
                department: "it",
                description: "Report an outage, fault, or degraded IT service.",
                kind: "incident",
                priority: Priority::High,
                workflow_key: None,
                form: vec![
                    field("service", "Affected service", FieldKind::Text, true),
                    field("impact", "Who is affected", FieldKind::Textarea, true),
                ],
            },
            PackCatalogueItem {
                key: "it-access-request",
                name: "Identity & access request",
                department: "it",
                description: "Request access to an application, mailbox, or security group.",
                kind: "request",
                priority: Priority::Normal,
                workflow_key: Some("it-access"),
                form: vec![
                    field("system", "System or group", FieldKind::Text, true),
                    field(
                        "justification",
                        "Business justification",
                        FieldKind::Textarea,
                        true,
                    ),
                ],
            },
            PackCatalogueItem {
                key: "it-change",
                name: "Standard IT change",
                department: "it",
                description: "Schedule a planned infrastructure or application change.",
                kind: "change",
                priority: Priority::Normal,
                workflow_key: None,
                form: vec![
                    field(
                        "window",
                        "Planned maintenance window",
                        FieldKind::Text,
                        true,
                    ),
                    field("rollback", "Rollback plan", FieldKind::Textarea, true),
                ],
            },
        ],
        sla_policies: vec![
            PackSla {
                department: "it",
                priority: Priority::High,
                response_minutes: 30,
                resolve_minutes: 360,
                warn_percent: 80,
                calendar: Some(work_calendar()),
            },
            PackSla {
                department: "it",
                priority: Priority::Urgent,
                response_minutes: 15,
                resolve_minutes: 240,
                warn_percent: 80,
                calendar: None,
            },
            PackSla {
                department: "it",
                priority: Priority::Normal,
                response_minutes: 60,
                resolve_minutes: 480,
                warn_percent: 80,
                calendar: Some(work_calendar()),
            },
        ],
    }
}

#[allow(clippy::too_many_lines)] // Static template data for the HR SML starter pack.
fn hr_pack() -> StarterPack {
    StarterPack {
        key: "hr",
        name: "HR & People (Starter / Mover / Leaver)",
        description: "Restricted HR queries plus cross-department onboarding and leaver workflows coordinating HR, IT and Facilities.",
        department: "hr",
        restricted: true,
        departments: vec![
            PackDepartment {
                key: "hr",
                name: "Human Resources",
                restricted: true,
            },
            PackDepartment {
                key: "it",
                name: "IT",
                restricted: false,
            },
            PackDepartment {
                key: "facilities",
                name: "Facilities & Estates",
                restricted: false,
            },
        ],
        workflows: vec![
            PackWorkflow {
                key: "sml-onboarding",
                name: "New starter onboarding",
                steps: vec![
                    step(
                        "hr-check",
                        "Confirm contract and start date",
                        "hr",
                        StepKind::Approval,
                        &[],
                        Some(16),
                    ),
                    step(
                        "it-setup",
                        "Create identity and issue hardware",
                        "it",
                        StepKind::Work,
                        &["hr-check"],
                        Some(24),
                    ),
                    step(
                        "site-badge",
                        "Prepare building pass and desk",
                        "facilities",
                        StepKind::Work,
                        &["hr-check"],
                        Some(24),
                    ),
                ],
            },
            PackWorkflow {
                key: "sml-leaver",
                name: "Employee leaver offboarding",
                steps: vec![
                    step(
                        "hr-confirm",
                        "Confirm final working day",
                        "hr",
                        StepKind::Approval,
                        &[],
                        Some(8),
                    ),
                    step(
                        "it-revoke",
                        "Disable accounts and recover devices",
                        "it",
                        StepKind::Work,
                        &["hr-confirm"],
                        Some(8),
                    ),
                    step(
                        "site-revoke",
                        "Revoke building access pass",
                        "facilities",
                        StepKind::Work,
                        &["hr-confirm"],
                        Some(8),
                    ),
                ],
            },
        ],
        catalogue: vec![
            PackCatalogueItem {
                key: "hr-starter",
                name: "New starter onboarding",
                department: "hr",
                description: "Coordinate HR, IT account/hardware provisioning and building access.",
                kind: "request",
                priority: Priority::Normal,
                workflow_key: Some("sml-onboarding"),
                form: vec![
                    field("person", "Full name", FieldKind::Text, true),
                    field("start_date", "Start date", FieldKind::Date, true),
                    field("site", "Primary site or office", FieldKind::Text, true),
                ],
            },
            PackCatalogueItem {
                key: "hr-leaver",
                name: "Employee leaver offboarding",
                department: "hr",
                description: "Coordinate HR offboarding, IT access revocation and badge collection.",
                kind: "request",
                priority: Priority::High,
                workflow_key: Some("sml-leaver"),
                form: vec![
                    field("person", "Employee name", FieldKind::Text, true),
                    field("leave_date", "Last working day", FieldKind::Date, true),
                ],
            },
            PackCatalogueItem {
                key: "hr-query",
                name: "Confidential HR query",
                department: "hr",
                description: "Private request visible only to the requester and Human Resources.",
                kind: "request",
                priority: Priority::Normal,
                workflow_key: None,
                form: vec![field(
                    "details",
                    "How can HR help?",
                    FieldKind::Textarea,
                    true,
                )],
            },
        ],
        sla_policies: vec![
            PackSla {
                department: "hr",
                priority: Priority::High,
                response_minutes: 120,
                resolve_minutes: 1200,
                warn_percent: 80,
                calendar: Some(work_calendar()),
            },
            PackSla {
                department: "hr",
                priority: Priority::Normal,
                response_minutes: 240,
                resolve_minutes: 2400,
                warn_percent: 80,
                calendar: Some(work_calendar()),
            },
        ],
    }
}

fn facilities_pack() -> StarterPack {
    StarterPack {
        key: "facilities",
        name: "Facilities & Estates",
        description: "Building and clinical/field equipment maintenance and physical site access requests.",
        department: "facilities",
        restricted: false,
        departments: vec![PackDepartment {
            key: "facilities",
            name: "Facilities & Estates",
            restricted: false,
        }],
        workflows: vec![PackWorkflow {
            key: "facilities-dispatch",
            name: "Site clearance and maintenance dispatch",
            steps: vec![
                step(
                    "clearance",
                    "Verify site access clearance",
                    "facilities",
                    StepKind::Approval,
                    &[],
                    Some(4),
                ),
                step(
                    "repair",
                    "Complete on-site repair",
                    "facilities",
                    StepKind::Work,
                    &["clearance"],
                    Some(24),
                ),
            ],
        }],
        catalogue: vec![
            PackCatalogueItem {
                key: "facilities-repair",
                name: "Building or equipment fault",
                department: "facilities",
                description: "Report a building, utilities, or specialist equipment maintenance fault.",
                kind: "incident",
                priority: Priority::High,
                workflow_key: Some("facilities-dispatch"),
                form: vec![
                    field("location", "Site and room", FieldKind::Text, true),
                    field(
                        "fault",
                        "Describe the fault or hazard",
                        FieldKind::Textarea,
                        true,
                    ),
                ],
            },
            PackCatalogueItem {
                key: "facilities-access",
                name: "Site access & badge request",
                department: "facilities",
                description: "Request physical access to a building or restricted plant area.",
                kind: "request",
                priority: Priority::Normal,
                workflow_key: None,
                form: vec![
                    field("site", "Site or building", FieldKind::Text, true),
                    field("reason", "Reason for access", FieldKind::Textarea, true),
                ],
            },
        ],
        sla_policies: vec![
            PackSla {
                department: "facilities",
                priority: Priority::Normal,
                response_minutes: 240,
                resolve_minutes: 2400,
                warn_percent: 80,
                calendar: Some(work_calendar()),
            },
            PackSla {
                department: "facilities",
                priority: Priority::High,
                response_minutes: 60,
                resolve_minutes: 480,
                warn_percent: 80,
                calendar: Some(work_calendar()),
            },
        ],
    }
}

fn finance_pack() -> StarterPack {
    StarterPack {
        key: "finance",
        name: "Finance & Procurement",
        description: "Purchase order approvals and invoice/expense queries.",
        department: "finance",
        restricted: false,
        departments: vec![PackDepartment {
            key: "finance",
            name: "Finance",
            restricted: false,
        }],
        workflows: vec![PackWorkflow {
            key: "finance-approval",
            name: "Purchase order approval",
            steps: vec![
                step(
                    "budget",
                    "Approve budget code",
                    "finance",
                    StepKind::Approval,
                    &[],
                    Some(16),
                ),
                step(
                    "issue",
                    "Issue purchase order",
                    "finance",
                    StepKind::Work,
                    &["budget"],
                    Some(16),
                ),
            ],
        }],
        catalogue: vec![
            PackCatalogueItem {
                key: "finance-purchase",
                name: "Purchase order request",
                department: "finance",
                description: "Request approval and issuance of a supplier purchase order.",
                kind: "request",
                priority: Priority::Normal,
                workflow_key: Some("finance-approval"),
                form: vec![
                    field("supplier", "Supplier name", FieldKind::Text, true),
                    field("amount", "Estimated amount", FieldKind::Number, true),
                    field("cost_centre", "Cost centre", FieldKind::Text, true),
                ],
            },
            PackCatalogueItem {
                key: "finance-invoice",
                name: "Invoice or expense query",
                department: "finance",
                description: "Ask about a payment, invoice reference, or expense claim.",
                kind: "request",
                priority: Priority::Normal,
                workflow_key: None,
                form: vec![
                    field(
                        "reference",
                        "Invoice or claim reference",
                        FieldKind::Text,
                        true,
                    ),
                    field("summary", "Query details", FieldKind::Textarea, true),
                ],
            },
        ],
        sla_policies: vec![PackSla {
            department: "finance",
            priority: Priority::Normal,
            response_minutes: 240,
            resolve_minutes: 1440,
            warn_percent: 80,
            calendar: Some(work_calendar()),
        }],
    }
}

#[allow(clippy::too_many_lines)] // Static template data.
fn legal_pack() -> StarterPack {
    StarterPack {
        key: "legal",
        name: "Legal, FOI & Statutory Complaints",
        description: "Restricted legal review, Freedom of Information (20-working-day statutory SLA) and statutory complaint tracking.",
        department: "legal",
        restricted: true,
        departments: vec![PackDepartment {
            key: "legal",
            name: "Legal & Governance",
            restricted: true,
        }],
        workflows: vec![PackWorkflow {
            key: "foi-statutory",
            name: "Freedom of Information statutory process",
            steps: vec![
                step(
                    "acknowledge",
                    "Log and acknowledge statutory request",
                    "legal",
                    StepKind::Work,
                    &[],
                    Some(16),
                ),
                step(
                    "review",
                    "Review disclosure and exemptions",
                    "legal",
                    StepKind::Approval,
                    &["acknowledge"],
                    Some(80),
                ),
                step(
                    "release",
                    "Issue final statutory response",
                    "legal",
                    StepKind::Work,
                    &["review"],
                    Some(40),
                ),
            ],
        }],
        catalogue: vec![
            PackCatalogueItem {
                key: "legal-foi",
                name: "Freedom of Information (FOI) request",
                department: "legal",
                description: "Track a statutory information request against a 20-working-day calendar.",
                kind: "request",
                priority: Priority::Normal,
                workflow_key: Some("foi-statutory"),
                form: vec![
                    field("applicant", "Applicant or reference", FieldKind::Text, true),
                    field("scope", "Information requested", FieldKind::Textarea, true),
                ],
            },
            PackCatalogueItem {
                key: "legal-complaint",
                name: "Statutory complaint",
                department: "legal",
                description: "Confidential statutory or regulatory complaint tracking.",
                kind: "request",
                priority: Priority::High,
                workflow_key: None,
                form: vec![field(
                    "summary",
                    "Complaint summary",
                    FieldKind::Textarea,
                    true,
                )],
            },
            PackCatalogueItem {
                key: "legal-contract",
                name: "Contract review",
                department: "legal",
                description: "Request legal review of a supplier agreement or DPA.",
                kind: "request",
                priority: Priority::Normal,
                workflow_key: None,
                form: vec![
                    field("counterparty", "Counterparty", FieldKind::Text, true),
                    field("deadline", "Target sign-off date", FieldKind::Date, false),
                ],
            },
        ],
        sla_policies: vec![
            PackSla {
                department: "legal",
                priority: Priority::High,
                response_minutes: 480,
                resolve_minutes: 4800,
                warn_percent: 75,
                calendar: Some(work_calendar()),
            },
            PackSla {
                department: "legal",
                priority: Priority::Normal,
                response_minutes: 960,
                // 20 working days × 8 hours/day = 9600 working minutes.
                resolve_minutes: 9600,
                warn_percent: 75,
                calendar: Some(work_calendar()),
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{form, workflow};

    #[test]
    fn every_starter_pack_has_valid_workflows_and_forms() {
        let packs = all();
        assert_eq!(packs.len(), 5);
        for pack in packs {
            for item in &pack.catalogue {
                assert!(
                    pack.sla_policies.iter().any(|p| {
                        p.department == item.department && p.priority == item.priority
                    }),
                    "no service target for {}",
                    item.key
                );
            }
            assert!(find(pack.key).is_some());
            for wf in &pack.workflows {
                assert!(
                    workflow::check(&wf.steps).is_empty(),
                    "invalid workflow {}",
                    wf.key
                );
            }
            for item in &pack.catalogue {
                assert!(
                    form::check_definition(&item.form).is_empty(),
                    "invalid form {}",
                    item.key
                );
            }
        }
        assert!(find("nonexistent").is_none());
    }
}
