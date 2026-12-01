//! Provider metadata retrieval and discovery results shared with the dashboard.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Metadata view for a provider, including providers awaiting their first check.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderMetadataView {
    /// Full metadata URL when configured explicitly.
    pub configured_url: Option<String>,
    /// Recorded outcomes from the most recent discovery run.
    pub report: Option<MetadataReport>,
}

/// Observations from a single sync's discovery phase.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataReport {
    /// When discovery started.
    #[serde(with = "time::serde::rfc3339")]
    pub checked_at: OffsetDateTime,
    /// Discovery outcomes, ordered by sync precedence.
    pub attempts: Vec<DiscoveryAttempt>,
    /// Method whose metadata was selected for the sync.
    pub selected: Option<DiscoveryMethod>,
    /// Original response body from the attempt that determined the result.
    pub source: Option<MetadataSourceText>,
}

/// Original HTTP response for the provider metadata JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataSourceText {
    /// Response URL, after any redirects.
    pub url: String,
    /// Provider metadata as received, without reserialization.
    pub text: String,
}

/// Mechanism used to locate provider metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscoveryMethod {
    /// Explicit URL from the source configuration.
    ConfiguredUrl,
    /// Standard well-known provider metadata URL.
    WellKnown,
    /// Standard well-known security.txt location.
    SecurityTxt,
    /// Legacy security.txt at the domain root.
    LegacySecurityTxt,
    /// Lookup of the CSAF discovery hostname.
    Dns,
}

/// Result of a single discovery method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscoveryStatus {
    /// Retrieved and parsed provider metadata.
    Found,
    /// The method supplied no metadata.
    Missing,
    /// Discovery or retrieval failed for this method.
    Error,
}

/// Outcome and evidence from one discovery method.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveryAttempt {
    /// Mechanism used for this check.
    pub method: DiscoveryMethod,
    /// URL or hostname initially checked.
    pub target: String,
    /// Result of this method.
    pub status: DiscoveryStatus,
    /// Explanation of a missing resource or failed check.
    pub message: Option<String>,
    /// Metadata URL derived from the check when one was available.
    pub metadata_url: Option<String>,
    /// Security.txt response, including when parsing failed.
    pub security_txt: Option<String>,
    /// DNS answer records returned by the lookup.
    pub dns_records: Vec<String>,
}
