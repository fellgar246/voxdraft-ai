use std::collections::BTreeSet;

use crate::classify::Lane;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobStatus {
    Success,
    Failure,
    Skipped,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaneReport {
    pub lane: Lane,
    pub revision: u64,
    pub status: JobStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AggregateDecision {
    Passed,
    Failed,
}

/// The current revision must succeed for every selected lane.
///
/// An older success does not cover a cancelled or missing current run.
pub fn aggregate(
    selected: &BTreeSet<Lane>,
    reports: &[LaneReport],
    current_revision: u64,
) -> AggregateDecision {
    let ready = selected.iter().all(|lane| {
        reports.iter().any(|report| {
            report.lane == *lane
                && report.revision == current_revision
                && report.status == JobStatus::Success
        })
    });
    if ready {
        AggregateDecision::Passed
    } else {
        AggregateDecision::Failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classify::Lane;

    fn report(lane: Lane, revision: u64, status: JobStatus) -> LaneReport {
        LaneReport {
            lane,
            revision,
            status,
        }
    }

    #[test]
    fn cancelled_stale_run_is_not_a_pass() {
        let selected = BTreeSet::from([Lane::PathValidation, Lane::UbuntuPortable]);
        let reports = vec![
            report(Lane::PathValidation, 1, JobStatus::Success),
            report(Lane::UbuntuPortable, 1, JobStatus::Success),
            report(Lane::PathValidation, 2, JobStatus::Cancelled),
            report(Lane::UbuntuPortable, 2, JobStatus::Success),
        ];
        assert_eq!(aggregate(&selected, &reports, 2), AggregateDecision::Failed);
    }

    #[test]
    fn current_success_ignores_an_older_cancelled_run() {
        let selected = BTreeSet::from([Lane::MacosNative]);
        let reports = vec![
            report(Lane::MacosNative, 1, JobStatus::Cancelled),
            report(Lane::MacosNative, 2, JobStatus::Success),
        ];
        assert_eq!(aggregate(&selected, &reports, 2), AggregateDecision::Passed);
    }

    #[test]
    fn skipped_or_missing_selected_lane_fails() {
        let selected = BTreeSet::from([Lane::UbuntuUi]);
        assert_eq!(
            aggregate(
                &selected,
                &[report(Lane::UbuntuUi, 4, JobStatus::Skipped)],
                4
            ),
            AggregateDecision::Failed
        );
        assert_eq!(aggregate(&selected, &[], 4), AggregateDecision::Failed);
    }

    #[test]
    fn empty_selection_passes() {
        assert_eq!(
            aggregate(&BTreeSet::new(), &[], 1),
            AggregateDecision::Passed
        );
    }
}
