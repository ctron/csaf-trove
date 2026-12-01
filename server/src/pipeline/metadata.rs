//! Records each CSAF provider metadata discovery method during sync.

use async_trait::async_trait;
use bytes::Bytes;
use csaf_trove_common::provider_metadata::{
    DiscoveryAttempt, DiscoveryMethod, DiscoveryStatus, MetadataReport, MetadataSourceText,
};
use csaf_walker::{
    metadata::{Error as MetadataError, MetadataSource},
    model::metadata::ProviderMetadata,
};
use hickory_resolver::TokioResolver;
use reqwest::{Response, StatusCode};
use sectxtlib::{ParseError, SecurityTxt};
use std::future::Future;
use thiserror::Error;
use time::OffsetDateTime;
use url::Url;
use walker_common::fetcher::{DataProcessor, Fetcher};

/// Parsed metadata already retrieved during discovery, shared with the walker.
#[derive(Debug)]
pub(super) struct SelectedMetadata(ProviderMetadata);

#[async_trait]
impl MetadataSource for SelectedMetadata {
    /// Returns the parsed result without fetching it again.
    async fn load_metadata(&self, _: &Fetcher) -> Result<ProviderMetadata, MetadataError> {
        Ok(self.0.clone())
    }
}

/// Failure of the discovery method that determined the sync result.
#[derive(Debug, Error)]
pub(super) enum DiscoveryError {
    /// None of the discovery methods supplied metadata.
    #[error("unable to discover metadata")]
    NotFound,
    /// Discovery stopped at this method under the normal precedence rules.
    #[error("metadata discovery failed at {target}: {message}")]
    Attempt {
        /// URL or hostname at which discovery failed.
        target: String,
        /// Diagnostic from the failed check.
        message: String,
    },
}

/// In-progress discovery attempt with its optional response and parsed metadata.
struct Probe {
    /// Evidence and outcome exposed to the user.
    attempt: DiscoveryAttempt,
    /// Original metadata response even when parsing fails.
    source: Option<MetadataSourceText>,
    /// Parsed metadata when the probe succeeds.
    parsed: Option<ProviderMetadata>,
}

impl Probe {
    /// Starts a probe with only its method and target known.
    fn new(method: DiscoveryMethod, target: String) -> Self {
        Self {
            attempt: DiscoveryAttempt {
                method,
                target,
                status: DiscoveryStatus::Missing,
                message: None,
                metadata_url: None,
                security_txt: None,
                dns_records: Vec::new(),
            },
            source: None,
            parsed: None,
        }
    }

    /// Finishes an unsuccessful probe with a diagnostic.
    fn finish(mut self, status: DiscoveryStatus, message: impl Into<String>) -> Self {
        self.attempt.status = status;
        self.attempt.message = Some(message.into());
        self
    }

    /// Retrieves metadata once from the URL found by this method and preserves its response.
    async fn fetch_metadata(mut self, fetcher: &Fetcher, url: String, allow_missing: bool) -> Self {
        self.attempt.metadata_url = Some(url.clone());
        let source = match fetcher.fetch_processed(url, MetadataResponse).await {
            Ok(Some(source)) => source,
            Ok(None) => {
                let status = if allow_missing {
                    DiscoveryStatus::Missing
                } else {
                    DiscoveryStatus::Error
                };
                return self.finish(status, "Provider metadata returned HTTP 404.");
            }
            Err(err) => return self.finish(DiscoveryStatus::Error, err.to_string()),
        };

        // Parse the original bytes so invalid UTF-8 cannot turn into valid metadata.
        let parsed = serde_json::from_slice::<ProviderMetadata>(&source.1);
        self.source = Some(MetadataSourceText {
            url: source.0,
            text: String::from_utf8_lossy(&source.1).into_owned(),
        });
        match parsed {
            Ok(metadata) => {
                self.parsed = Some(metadata);
                self.attempt.status = DiscoveryStatus::Found;
                self
            }
            Err(err) => self.finish(
                DiscoveryStatus::Error,
                format!("Invalid provider metadata: {err}"),
            ),
        }
    }
}

/// Reads the response URL and body while retaining the fetcher's HTTP retry handling.
struct MetadataResponse;

impl DataProcessor for MetadataResponse {
    type Type = Option<(String, Bytes)>;

    /// Keeps the final response URL and treats HTTP 404 as an absent resource.
    async fn process(&self, response: Response) -> Result<Self::Type, reqwest::Error> {
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let response = response.error_for_status()?;
        let url = response.url().to_string();
        Ok(Some((url, response.bytes().await?)))
    }
}

/// Fetches a security.txt file, records it, and follows the first valid HTTPS CSAF entry.
async fn security_txt(fetcher: &Fetcher, method: DiscoveryMethod, url: String) -> Probe {
    let probe = Probe::new(method, url.clone());
    let text = match fetcher.fetch::<Option<String>>(url).await {
        Ok(Some(text)) => text,
        Ok(None) => {
            return probe.finish(DiscoveryStatus::Missing, "security.txt returned HTTP 404.");
        }
        Err(err) => return probe.finish(DiscoveryStatus::Error, err.to_string()),
    };
    let metadata_url = security_txt_url(&text);
    let mut probe = probe;
    probe.attempt.security_txt = Some(text);
    match metadata_url {
        Ok(Some(url)) => probe.fetch_metadata(fetcher, url.into(), false).await,
        Ok(None) => probe.finish(DiscoveryStatus::Missing, "No valid HTTPS CSAF entry."),
        Err(err) => probe.finish(
            DiscoveryStatus::Error,
            format!("Invalid security.txt: {err}"),
        ),
    }
}

/// Selects the first valid HTTPS entry from the parser's dedicated CSAF field.
fn security_txt_url(text: &str) -> Result<Option<Url>, ParseError> {
    Ok(SecurityTxt::parse(text)?
        .csaf
        .into_iter()
        .filter_map(|entry| Url::parse(entry.uri.as_str()).ok())
        .find(|url| url.scheme() == "https"))
}

/// Resolves the CSAF discovery hostname and fetches metadata if it has an address.
async fn dns(fetcher: &Fetcher, host: String) -> Probe {
    let mut probe = Probe::new(DiscoveryMethod::Dns, host.clone());
    #[cfg(any(unix, target_os = "windows"))]
    let resolver = TokioResolver::builder_tokio().and_then(|builder| builder.build());
    #[cfg(not(any(unix, target_os = "windows")))]
    let resolver =
        TokioResolver::builder_with_config(Default::default(), Default::default()).build();
    let resolver = match resolver {
        Ok(resolver) => resolver,
        Err(err) => {
            return probe.finish(
                DiscoveryStatus::Error,
                format!("DNS resolver setup failed: {err}"),
            );
        }
    };
    match resolver.lookup_ip(&host).await {
        Ok(result) => {
            probe.attempt.dns_records = result
                .as_lookup()
                .answers()
                .iter()
                .map(ToString::to_string)
                .collect();
            if result.iter().next().is_none() {
                return probe.finish(DiscoveryStatus::Missing, "No DNS address records found.");
            }
        }
        Err(err) if err.is_no_records_found() => {
            return probe.finish(DiscoveryStatus::Missing, "No DNS address records found.");
        }
        Err(err) => {
            return probe.finish(DiscoveryStatus::Error, format!("DNS lookup failed: {err}"));
        }
    }
    probe
        .fetch_metadata(fetcher, format!("https://{host}"), true)
        .await
}

/// Runs the domain checks concurrently and returns them in the walker's discovery order.
async fn domain_probes(
    fetcher: &Fetcher,
    origin: &str,
    dns_probe: impl Future<Output = Probe>,
) -> [Probe; 4] {
    let well_known = format!("{origin}/.well-known/csaf/provider-metadata.json");
    let (well_known, security, legacy, dns) = tokio::join!(
        Probe::new(DiscoveryMethod::WellKnown, well_known.clone())
            .fetch_metadata(fetcher, well_known, true),
        security_txt(
            fetcher,
            DiscoveryMethod::SecurityTxt,
            format!("{origin}/.well-known/security.txt")
        ),
        security_txt(
            fetcher,
            DiscoveryMethod::LegacySecurityTxt,
            format!("{origin}/security.txt")
        ),
        dns_probe,
    );
    [well_known, security, legacy, dns]
}

/// Keeps every outcome and applies the walker's first-success-or-error rule.
fn report(
    mut probes: impl AsMut<[Probe]> + IntoIterator<Item = Probe>,
    checked_at: OffsetDateTime,
) -> (MetadataReport, Result<SelectedMetadata, DiscoveryError>) {
    let mut source = None;
    let mut selected = None;
    let mut result = Err(DiscoveryError::NotFound);
    if let Some(probe) = probes
        .as_mut()
        .iter_mut()
        .find(|probe| probe.attempt.status != DiscoveryStatus::Missing)
    {
        source = probe.source.take();
        if let Some(metadata) = probe.parsed.take() {
            selected = Some(probe.attempt.method);
            result = Ok(SelectedMetadata(metadata));
        } else {
            result = Err(DiscoveryError::Attempt {
                target: probe.attempt.target.clone(),
                message: probe.attempt.message.clone().unwrap_or_default(),
            });
        }
    }
    (
        MetadataReport {
            checked_at,
            attempts: probes.into_iter().map(|probe| probe.attempt).collect(),
            selected,
            source,
        },
        result,
    )
}

/// Captures all applicable discovery outcomes and the metadata to pass into the walker.
pub(super) async fn discover(
    fetcher: &Fetcher,
    configured: &str,
) -> (MetadataReport, Result<SelectedMetadata, DiscoveryError>) {
    let checked_at = OffsetDateTime::now_utc();
    if let Ok(url) = Url::parse(configured) {
        let probe = Probe::new(DiscoveryMethod::ConfiguredUrl, configured.to_string())
            .fetch_metadata(fetcher, url.into(), false)
            .await;
        return report([probe], checked_at);
    }

    let origin = format!("https://{configured}");
    let probes = domain_probes(
        fetcher,
        &origin,
        dns(fetcher, format!("csaf.data.security.{configured}")),
    )
    .await;
    report(probes, checked_at)
}

#[cfg(test)]
mod tests;
