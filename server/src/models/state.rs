use csaf_trove_common::{PhaseTiming, PipelinePhase};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Persisted state tracking incremental sync progress for a provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncState {
    /// Domain name of the provider.
    pub domain: String,
    /// Timestamp of the last successful sync.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub last_sync: Option<OffsetDateTime>,
    /// Opaque token for incremental fetching (typically a timestamp).
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub since_token: Option<OffsetDateTime>,
    /// Number of documents fetched during the last sync.
    pub documents_synced: u64,
    /// Number of documents validated during the last run.
    #[serde(default)]
    pub documents_validated: u64,
    /// Number of documents reported as not found during the last run.
    #[serde(default)]
    pub documents_missing: u64,
    /// Total number of documents known for this provider.
    pub documents_total: u64,
}

impl SyncState {
    /// Creates a new empty sync state for the given domain.
    pub fn new(domain: String) -> Self {
        Self {
            domain,
            last_sync: None,
            since_token: None,
            documents_synced: 0,
            documents_validated: 0,
            documents_missing: 0,
            documents_total: 0,
        }
    }
}

/// Snapshot of a running or recently completed pipeline job.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobStatus {
    /// Current lifecycle phase of the job.
    pub status: JobPhase,
    /// When the job was started.
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    /// When the job finished, if it has.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub completed_at: Option<OffsetDateTime>,
    /// Current pipeline stage.
    pub phase: Option<PipelinePhase>,
    /// Documents fetched so far.
    pub documents_synced: u64,
    /// Documents validated so far.
    pub documents_validated: u64,
    /// Documents the provider reported as not found.
    #[serde(default)]
    pub documents_missing: u64,
    /// Total documents expected.
    pub documents_total: u64,
    /// Total distributions for the current phase.
    pub distributions_total: u64,
    /// Current distribution being processed (1-based).
    pub distribution_index: u64,
    /// Documents processed in the current distribution.
    pub distribution_documents_current: u64,
    /// Total documents expected in the current distribution.
    pub distribution_documents_total: u64,
    /// Items processed in the current phase (generic, phase-agnostic).
    #[serde(default)]
    pub phase_current: u64,
    /// Total items expected in the current phase; zero means the total is unknown.
    #[serde(default)]
    pub phase_total: u64,
    /// Error message if the job failed.
    pub error: Option<String>,
    /// Pipeline phases that have already completed, with their start and end.
    #[serde(default)]
    pub completed_phases: Vec<PhaseTiming>,
    /// Phases this kind of job runs through in order; empty when unknown.
    #[serde(default)]
    pub planned_phases: Vec<PipelinePhase>,
    /// When the previous run completed (carried forward when a new run starts).
    #[serde(skip)]
    pub last_completed_at: Option<OffsetDateTime>,
    /// When the current pipeline phase began.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub phase_started_at: Option<OffsetDateTime>,
}

impl JobStatus {
    /// Records the current phase as completed at `now`, returning it.
    pub fn complete_phase(&mut self, now: OffsetDateTime) -> Option<PhaseTiming> {
        let phase = self.phase.take()?;
        let timing = PhaseTiming {
            phase,
            started_at: self.phase_started_at.unwrap_or(now),
            completed_at: now,
        };
        self.completed_phases.push(timing.clone());
        Some(timing)
    }
}

/// Lifecycle phases of a pipeline job.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum JobPhase {
    /// Waiting to start.
    Pending,
    /// Currently executing.
    Running,
    /// Finished successfully.
    Completed,
    /// Finished with an error.
    Failed,
}
