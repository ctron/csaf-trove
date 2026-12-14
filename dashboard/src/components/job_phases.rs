//! Per-phase breakdown of a provider's current or latest pipeline job.

use crate::{
    components::{
        badge::{Badge, BadgeVariant},
        table::{Table, Tbody, Td, Th, Thead},
    },
    models::JobStatus,
};
use csaf_trove_common::{PhaseTiming, PipelinePhase, format_duration_hms};
use leptos::prelude::*;
use std::time::Duration;
use time::{OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};

/// Where a phase stands within a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseState {
    /// The phase finished.
    Completed,
    /// The phase is executing now.
    Running,
    /// The job failed during this phase.
    Failed,
    /// The phase has not started yet.
    Pending,
    /// The job moved past the phase without entering it.
    Skipped,
    /// The job failed before reaching the phase.
    NotRun,
}

impl PhaseState {
    /// Returns the label and color of the state.
    fn presentation(self) -> (&'static str, BadgeVariant) {
        match self {
            Self::Completed => ("Completed", BadgeVariant::Success),
            Self::Running => ("Running", BadgeVariant::Warning),
            Self::Failed => ("Failed", BadgeVariant::Danger),
            Self::Pending => ("Pending", BadgeVariant::Neutral),
            Self::Skipped => ("Skipped", BadgeVariant::Neutral),
            Self::NotRun => ("Not run", BadgeVariant::Neutral),
        }
    }
}

/// One row of the phase breakdown.
#[derive(Debug, Clone, PartialEq)]
pub struct PhaseRow {
    /// The phase.
    pub phase: PipelinePhase,
    /// Where the phase stands.
    pub state: PhaseState,
    /// When the phase started.
    pub started_at: Option<OffsetDateTime>,
    /// When the phase ended.
    pub completed_at: Option<OffsetDateTime>,
    /// Time spent in the phase so far, or in total once it ended.
    pub duration_seconds: Option<f64>,
}

/// Parses an optional RFC 3339 timestamp.
fn parse(timestamp: Option<&str>) -> Option<OffsetDateTime> {
    timestamp.and_then(|t| OffsetDateTime::parse(t, &Rfc3339).ok())
}

/// Converts a recorded phase into a completed row.
fn completed_row(timing: &PhaseTiming) -> PhaseRow {
    PhaseRow {
        phase: timing.phase,
        state: PhaseState::Completed,
        started_at: Some(timing.started_at),
        completed_at: Some(timing.completed_at),
        duration_seconds: Some((timing.completed_at - timing.started_at).as_seconds_f64()),
    }
}

/// Combines completed, current and planned phases into rows in execution order.
pub fn phase_rows(job: &JobStatus) -> Vec<PhaseRow> {
    let current_started = parse(job.phase_started_at.as_deref());
    let current = job.phase.map(|phase| match job.status.as_str() {
        "failed" => {
            let completed_at = parse(job.completed_at.as_deref());
            PhaseRow {
                phase,
                state: PhaseState::Failed,
                started_at: current_started,
                completed_at,
                duration_seconds: current_started
                    .zip(completed_at)
                    .map(|(start, end)| (end - start).as_seconds_f64()),
            }
        }
        _ => PhaseRow {
            phase,
            state: PhaseState::Running,
            started_at: current_started,
            completed_at: None,
            duration_seconds: job.phase_elapsed_seconds,
        },
    });
    let completed = |phase| {
        job.completed_phases
            .iter()
            .find(|timing| timing.phase == phase)
            .map(completed_row)
    };

    if job.planned_phases.is_empty() {
        // Without a plan, show only what is known to have happened.
        return job
            .completed_phases
            .iter()
            .filter_map(|timing| completed(timing.phase))
            .chain(current)
            .collect();
    }

    let current_index = job
        .phase
        .and_then(|phase| job.planned_phases.iter().position(|p| *p == phase));
    job.planned_phases
        .iter()
        .enumerate()
        .map(|(index, &phase)| {
            if let Some(row) = completed(phase) {
                return row;
            }
            if let Some(row) = current.as_ref().filter(|row| row.phase == phase) {
                return row.clone();
            }
            let state = match (job.status.as_str(), current_index) {
                ("running", Some(current)) if index > current => PhaseState::Pending,
                ("running", None) => PhaseState::Pending,
                ("failed", Some(current)) if index > current => PhaseState::NotRun,
                _ => PhaseState::Skipped,
            };
            PhaseRow {
                phase,
                state,
                started_at: None,
                completed_at: None,
                duration_seconds: None,
            }
        })
        .collect()
}

/// Formats a timestamp as UTC date and time, or a dash when absent.
fn format_time(timestamp: Option<OffsetDateTime>) -> String {
    timestamp
        .map(|ts| ts.to_offset(UtcOffset::UTC))
        .map(|ts| {
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                ts.year(),
                u8::from(ts.month()),
                ts.day(),
                ts.hour(),
                ts.minute(),
                ts.second(),
            )
        })
        .unwrap_or_else(|| "-".to_string())
}

/// Formats an RFC 3339 timestamp as UTC date and time, keeping unparsable input as is.
pub fn format_timestamp(timestamp: &str) -> String {
    match parse(Some(timestamp)) {
        Some(ts) => format_time(Some(ts)),
        None => timestamp.to_string(),
    }
}

/// Formats a duration in seconds, or a dash when absent.
fn format_seconds(seconds: Option<f64>) -> String {
    seconds
        .map(|s| format_duration_hms(Duration::from_secs_f64(s.max(0.0)), false))
        .unwrap_or_else(|| "-".to_string())
}

/// Table of a job's phases with their state, start, end and duration.
#[component]
pub fn JobPhases(
    /// The job to break down.
    job: JobStatus,
) -> impl IntoView {
    view! { <PhaseTable rows=phase_rows(&job) /> }
}

/// Table of the phases a past sync run recorded.
#[component]
pub fn RecordedPhases(
    /// Completed phases with their start and end.
    phases: Vec<PhaseTiming>,
) -> impl IntoView {
    view! { <PhaseTable rows=phases.iter().map(completed_row).collect() /> }
}

/// Renders phase rows, or a note when none were recorded.
#[component]
fn PhaseTable(
    /// Rows in execution order.
    rows: Vec<PhaseRow>,
) -> impl IntoView {
    if rows.is_empty() {
        return view! {
            <p class="text-gray-500 dark:text-gray-400 py-4">
                "No phase details were recorded for this run."
            </p>
        }
        .into_any();
    }
    view! {
        <Table>
            <Thead>
                <tr>
                    <Th>"Phase"</Th>
                    <Th>"State"</Th>
                    <Th>"Started (UTC)"</Th>
                    <Th>"Finished (UTC)"</Th>
                    <Th>"Duration"</Th>
                </tr>
            </Thead>
            <Tbody>
                {rows.into_iter().map(|row| {
                    let (label, variant) = row.state.presentation();
                    view! {
                        <tr>
                            <Td>{row.phase.as_ref().to_string()}</Td>
                            <Td><Badge variant=variant>{label}</Badge></Td>
                            <Td class="whitespace-nowrap">{format_time(row.started_at)}</Td>
                            <Td class="whitespace-nowrap">{format_time(row.completed_at)}</Td>
                            <Td class="whitespace-nowrap">{format_seconds(row.duration_seconds)}</Td>
                        </tr>
                    }
                }).collect::<Vec<_>>()}
            </Tbody>
        </Table>
    }
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a job from JSON as the server sends it.
    fn job(value: serde_json::Value) -> JobStatus {
        let mut base = serde_json::json!({
            "started_at": "2026-12-14T08:00:00Z",
            "documents_synced": 0, "documents_validated": 0, "documents_total": 0,
            "planned_phases": ["maintenance", "checkout", "discover", "sync", "commit"],
            "completed_phases": [
                {"phase": "maintenance", "started_at": "2026-12-14T08:00:00Z", "completed_at": "2026-12-14T08:00:01Z"},
                {"phase": "discover", "started_at": "2026-12-14T08:00:01Z", "completed_at": "2026-12-14T08:00:31Z"}
            ],
            "phase": "sync",
            "phase_started_at": "2026-12-14T08:00:31Z",
            "phase_elapsed_seconds": 90
        });
        if let (Some(base), Some(extra)) = (base.as_object_mut(), value.as_object()) {
            base.extend(extra.clone());
        }
        serde_json::from_value(base).unwrap()
    }

    /// Returns the state of every row.
    fn states(rows: &[PhaseRow]) -> Vec<(PipelinePhase, PhaseState)> {
        rows.iter().map(|row| (row.phase, row.state)).collect()
    }

    /// A running job shows finished, skipped, current and pending phases in plan order.
    #[test]
    fn running_job() {
        let rows = phase_rows(&job(serde_json::json!({"status": "running"})));
        assert_eq!(
            states(&rows),
            [
                (PipelinePhase::Maintenance, PhaseState::Completed),
                (PipelinePhase::Checkout, PhaseState::Skipped),
                (PipelinePhase::Discover, PhaseState::Completed),
                (PipelinePhase::Sync, PhaseState::Running),
                (PipelinePhase::Commit, PhaseState::Pending),
            ]
        );
        assert_eq!(rows[2].duration_seconds, Some(30.0));
        assert_eq!(rows[3].duration_seconds, Some(90.0));
        assert_eq!(format_time(rows[3].started_at), "2026-12-14 08:00:31");
        assert_eq!(rows[3].completed_at, None);
        assert_eq!(
            format_timestamp("2026-12-14T09:00:31.5+01:00"),
            "2026-12-14 08:00:31"
        );
        assert_eq!(format_timestamp("garbage"), "garbage");
    }

    /// A failed job marks the failing phase and leaves later phases unrun.
    #[test]
    fn failed_job() {
        let rows = phase_rows(&job(serde_json::json!({
            "status": "failed", "completed_at": "2026-12-14T08:02:31Z"
        })));
        assert_eq!(rows[3].state, PhaseState::Failed);
        assert_eq!(rows[3].duration_seconds, Some(120.0));
        assert_eq!(rows[4].state, PhaseState::NotRun);
    }

    /// A completed job reports every phase it never entered as skipped.
    #[test]
    fn completed_job() {
        let rows = phase_rows(&job(
            serde_json::json!({"status": "completed", "phase": null}),
        ));
        assert_eq!(rows[3].state, PhaseState::Skipped);
        assert_eq!(rows[4].state, PhaseState::Skipped);
    }

    /// Jobs restored after a restart have no plan and show only recorded phases.
    #[test]
    fn restored_job() {
        let rows = phase_rows(&job(serde_json::json!({
            "status": "completed", "phase": null, "planned_phases": []
        })));
        assert_eq!(
            states(&rows),
            [
                (PipelinePhase::Maintenance, PhaseState::Completed),
                (PipelinePhase::Discover, PhaseState::Completed),
            ]
        );
    }

    /// Runs recorded before phases were persisted have no rows.
    #[test]
    fn job_without_plan() {
        let rows = phase_rows(&job(serde_json::json!({
            "status": "completed", "phase": null, "planned_phases": [], "completed_phases": []
        })));
        assert!(rows.is_empty());
    }
}
