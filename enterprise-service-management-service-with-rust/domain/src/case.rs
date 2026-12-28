//! Case priority and status, and which status changes are allowed (spec §5.4).

use serde::{Deserialize, Serialize};

/// How urgent a case is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    /// When convenient.
    Low,
    /// The usual.
    #[default]
    Normal,
    /// Ahead of the usual.
    High,
    /// Now.
    Urgent,
}

impl Priority {
    /// The stored spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Normal => "normal",
            Self::High => "high",
            Self::Urgent => "urgent",
        }
    }
}

/// Where a case is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Not yet picked up.
    New,
    /// Being worked.
    InProgress,
    /// Waiting for someone outside the team.
    Waiting,
    /// Done; the requester may reopen it.
    Resolved,
    /// Finished.
    Closed,
    /// Refused at an approval.
    Rejected,
    /// Withdrawn.
    Cancelled,
}

impl Status {
    /// The stored spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::InProgress => "in_progress",
            Self::Waiting => "waiting",
            Self::Resolved => "resolved",
            Self::Closed => "closed",
            Self::Rejected => "rejected",
            Self::Cancelled => "cancelled",
        }
    }

    /// Whether no more work is expected.
    #[must_use]
    pub fn is_finished(self) -> bool {
        matches!(
            self,
            Self::Resolved | Self::Closed | Self::Rejected | Self::Cancelled
        )
    }

    /// Whether a person may move a case from this status to `next`.
    #[must_use]
    pub fn may_become(self, next: Self) -> bool {
        use Status::{Cancelled, Closed, InProgress, New, Resolved, Waiting};
        matches!(
            (self, next),
            (New, InProgress | Waiting | Resolved | Cancelled)
                | (InProgress, Waiting | Resolved | Cancelled)
                | (Waiting, InProgress | Resolved | Cancelled)
                | (Resolved, InProgress | Closed)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::Status;

    #[test]
    fn finished_cases_do_not_move_except_to_reopen_a_resolved_one() {
        assert!(Status::Resolved.may_become(Status::InProgress));
        assert!(!Status::Closed.may_become(Status::InProgress));
        assert!(!Status::Rejected.may_become(Status::Resolved));
        assert!(!Status::New.may_become(Status::Closed));
    }
}
