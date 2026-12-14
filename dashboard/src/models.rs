use csaf_trove_common::document_checks::{DocumentCheckSummary, DocumentChecks};
use csaf_trove_common::{PhaseTiming, PipelinePhase, SyncPoint};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn default_version_count() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderSummary {
    /// Document counts by CSAF specification version; absent before revalidation.
    #[serde(default)]
    pub csaf_versions: Option<BTreeMap<String, u64>>,
    /// Independent essential document outcome counts; absent in old cached summaries.
    #[serde(default)]
    pub checks: Option<DocumentCheckSummary>,
    pub provider: String,
    pub publisher_name: Option<String>,
    pub validated_at: String,
    pub document_count: u64,
    pub profiles: ProfileResults,
    #[serde(default)]
    pub signatures: Option<SignatureSummary>,
    pub top_failing_tests: Vec<FailingTest>,
    /// Number of documents with retrieval errors.
    #[serde(default)]
    pub retrieval_errors: u64,
    /// Whether the provider consents to being mirrored (`mirror_on_CSAF_aggregators`).
    #[serde(default = "default_true")]
    pub mirror_on_aggregators: bool,
    /// Operator note from the source configuration.
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileResults {
    pub basic: Option<ProfileSummary>,
    pub extended: Option<ProfileSummary>,
    pub full: Option<ProfileSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileSummary {
    pub valid: u64,
    pub invalid: u64,
    pub pass_rate: f64,
}

/// Aggregate signature validation counts for a provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignatureSummary {
    /// Documents with a valid signature.
    pub valid: u64,
    /// Documents with an invalid signature.
    pub invalid: u64,
    /// Documents with no signature file.
    pub missing: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FailingTest {
    pub test_id: String,
    pub count: u64,
    pub severity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderDetail {
    pub summary: ProviderSummary,
    pub metrics: Option<MetricsTimeSeries>,
    #[serde(default)]
    pub history: Vec<csaf_trove_common::CommitInfo>,
    #[serde(default)]
    pub distributions: Vec<DistributionHealth>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistributionHealth {
    pub label: String,
    pub kind: String,
    pub url: String,
    #[serde(default)]
    pub tlp_labels: Vec<String>,
    pub document_count: u64,
    /// Server-reported index body size, when available.
    #[serde(default)]
    pub download_size_bytes: Option<u64>,
    /// Index body size after HTTP decompression.
    #[serde(default)]
    pub decoded_size_bytes: Option<u64>,
    /// Documents with essential check issues, excluding CSAF test results.
    pub check_issues: u64,
    #[serde(default)]
    pub skipped: bool,
    #[serde(default)]
    pub distribution_error: Option<String>,
    #[serde(default)]
    pub basic_pass_rate: Option<f64>,
    #[serde(default)]
    pub extended_pass_rate: Option<f64>,
    #[serde(default)]
    pub full_pass_rate: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricsTimeSeries {
    pub provider: String,
    pub entries: Vec<MetricsEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricsEntry {
    /// Independent outcomes, absent for historical snapshots predating these checks.
    #[serde(default)]
    pub checks: Option<DocumentCheckSummary>,
    pub date: String,
    pub document_count: u64,
    pub basic: Option<MetricsProfileEntry>,
    pub extended: Option<MetricsProfileEntry>,
    pub full: Option<MetricsProfileEntry>,
    #[serde(default)]
    pub signatures: Option<MetricsSignatureEntry>,
    /// Number of documents with retrieval errors.
    #[serde(default)]
    pub retrieval_errors: u64,
}

/// Signature validation counts for a metrics entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricsSignatureEntry {
    /// Documents with a valid signature.
    pub valid: u64,
    /// Documents with an invalid signature.
    pub invalid: u64,
    /// Documents with no signature.
    pub missing: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricsProfileEntry {
    pub valid: u64,
    pub invalid: u64,
    pub pass_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobStatus {
    pub status: String,
    pub started_at: String,
    pub completed_at: Option<String>,
    pub phase: Option<PipelinePhase>,
    pub documents_synced: u64,
    pub documents_validated: u64,
    #[serde(default)]
    pub documents_missing: u64,
    pub documents_total: u64,
    #[serde(default)]
    pub distributions_total: u64,
    #[serde(default)]
    pub distribution_index: u64,
    #[serde(default)]
    pub distribution_documents_current: u64,
    #[serde(default)]
    pub distribution_documents_total: u64,
    #[serde(default)]
    pub phase_current: u64,
    #[serde(default)]
    pub phase_total: u64,
    pub error: Option<String>,
    /// Pipeline phases that have already completed, with their start and end.
    #[serde(default)]
    pub completed_phases: Vec<PhaseTiming>,
    /// Phases this kind of job runs through in order; empty when unknown.
    #[serde(default)]
    pub planned_phases: Vec<PipelinePhase>,
    /// When the current phase started.
    #[serde(default)]
    pub phase_started_at: Option<String>,
    /// Elapsed seconds (running) or total seconds (completed/failed).
    pub duration_seconds: Option<f64>,
    /// Elapsed time in the current phase.
    #[serde(default)]
    pub phase_elapsed_seconds: Option<f64>,
    /// Pre-formatted ETA string (e.g. "~5m 30s"), only while running.
    #[serde(default)]
    pub eta: Option<String>,
    /// When the provider last completed a sync (ISO 8601).
    #[serde(default)]
    pub last_run: Option<String>,
    /// Recent sync points in chronological order.
    #[serde(default)]
    pub recent_sync_points: Vec<SyncPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentValidation {
    /// Independent essential document outcomes.
    #[serde(default)]
    pub checks: DocumentChecks,
    pub tracking_id: String,
    pub title: String,
    pub url: String,
    pub profiles: DocumentProfileResults,
    pub signature_error: Option<String>,
    /// Failed digest check when the other supplied digest matched.
    #[serde(default)]
    pub signature_warning: Option<String>,
    pub signature_present: bool,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub publisher_name: Option<String>,
    #[serde(default)]
    pub initial_release_date: Option<String>,
    #[serde(default)]
    pub current_release_date: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub revision: Option<String>,
    #[serde(default)]
    pub aggregate_severity: Option<String>,
    #[serde(default)]
    pub csaf_version: Option<String>,
    #[serde(default)]
    pub revision_history: Vec<RevisionEntry>,
    /// Number of distinct git versions.
    #[serde(default = "default_version_count")]
    pub version_count: u32,
    /// Retrieval error message from the last sync attempt.
    #[serde(default)]
    pub retrieval_error: Option<String>,
    /// Whether the provider consents to being mirrored; when false, raw documents and diffs are not served.
    #[serde(default = "default_true")]
    pub mirror_on_aggregators: bool,
}

/// A single entry in the CSAF revision history.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevisionEntry {
    /// Revision version number.
    pub number: String,
    /// Date of this revision.
    pub date: String,
    /// Short description of the changes.
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentProfileResults {
    pub basic: Option<DocumentProfileDetail>,
    pub extended: Option<DocumentProfileDetail>,
    pub full: Option<DocumentProfileDetail>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentProfileDetail {
    pub passed: bool,
    pub error_count: u64,
    pub warning_count: u64,
    pub info_count: u64,
    #[serde(default)]
    pub total_tests: u64,
    #[serde(default)]
    pub failing_test_count: u64,
    pub failing_tests: Vec<DocumentCheckFailure>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentCheckFailure {
    pub test_id: String,
    pub message: String,
    pub severity: String,
}

/// Paginated document validation results.
pub type PaginatedDocuments = csaf_trove_common::Paginated<DocumentValidation>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentVersionInfo {
    pub commit_id: String,
    pub timestamp: i64,
    pub message: String,
    pub is_latest: bool,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub current_release_date: Option<String>,
}

/// Paginated document version history.
pub type PaginatedVersions = csaf_trove_common::Paginated<DocumentVersionInfo>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoricalDocument {
    pub tracking_id: String,
    pub title: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub publisher_name: Option<String>,
    #[serde(default)]
    pub initial_release_date: Option<String>,
    #[serde(default)]
    pub current_release_date: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub revision: Option<String>,
    #[serde(default)]
    pub aggregate_severity: Option<String>,
    #[serde(default)]
    pub csaf_version: Option<String>,
    #[serde(default)]
    pub revision_history: Vec<RevisionEntry>,
    pub commit_id: String,
    pub timestamp: i64,
}

/// Tag indicating how a diff line relates to the comparison.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffTag {
    /// Line is unchanged between versions.
    Equal,
    /// Line was added in the newer version.
    Insert,
    /// Line was removed from the older version.
    Delete,
}

/// A single line in a structured diff between two document versions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffLineInfo {
    /// Whether this line is unchanged, inserted, or deleted.
    pub tag: DiffTag,
    /// The line content (without trailing newline).
    pub content: String,
}

/// URL-encodes a path segment so that characters like `/` and `:` are percent-escaped.
pub fn encode_path_segment(s: &str) -> String {
    js_sys::encode_uri_component(s)
        .as_string()
        .unwrap_or_default()
}
