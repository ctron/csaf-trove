use super::{
    index::MeasuredIndexSource,
    membership::{DistributionMembership, MembershipSource},
    metadata::discover,
    store::{TroveStoreError, TroveStoreVisitor},
};
use crate::{
    AppState,
    models::{result::DistributionResourceSize, source::Source as AppSource},
};
use anyhow::Result;
use csaf_walker::{
    common::{
        fetcher::{self, Fetcher},
        progress::{Progress, ProgressBar},
        retrieve::RetrievalError,
    },
    discover::{DiscoveredAdvisory, DistributionContext},
    model::metadata::TlpLabel,
    retrieve::{RetrievalContext, RetrievedAdvisory, RetrievedVisitor, RetrievingVisitor},
    source::{HttpOptions, HttpSource, HttpSourceError, Source},
    walker::Walker,
};
use parking_lot::Mutex;
use reqwest::StatusCode;
use std::{
    collections::{BTreeMap, HashSet},
    fmt::Debug,
    path::Path,
    sync::Arc,
    sync::atomic::{AtomicU64, Ordering},
    time::SystemTime,
};
use time::OffsetDateTime;
use walker_common::utils::url::Urlify;

/// A document that could not be retrieved during sync.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RetrievalFailure {
    /// URL of the document that failed to download.
    pub url: String,
    /// Human-readable error description.
    pub error: String,
    /// The provider reported the document as not found (HTTP 404).
    #[serde(default)]
    pub missing: bool,
}

/// Returns whether a source error means the document does not exist at the provider.
fn is_not_found(err: &HttpSourceError) -> bool {
    matches!(
        err,
        HttpSourceError::Fetcher(fetcher::Error::ClientError(StatusCode::NOT_FOUND))
    )
}

/// Result of a successful sync run.
pub struct SyncResult {
    /// Complete indexes discovered before filtering unchanged advisories.
    pub membership: DistributionMembership,
    /// Index sizes measured during this sync, keyed by distribution URL.
    pub distribution_sizes: BTreeMap<String, DistributionResourceSize>,
    /// Documents that could not be retrieved.
    pub retrieval_errors: Vec<RetrievalFailure>,
    /// Distribution feeds that could not be loaded (e.g. 403 on restricted TLP feeds).
    pub distribution_errors: Vec<RetrievalFailure>,
    /// Time the sync started, to be used as the next `since` token once the whole run succeeded.
    pub started_at: OffsetDateTime,
}

impl SyncResult {
    /// Number of documents the provider reported as not found.
    pub fn missing_count(&self) -> u64 {
        self.retrieval_errors.iter().filter(|f| f.missing).count() as u64
    }
}

/// Wraps [`TroveStoreVisitor`] to increment the synced document count and collect retrieval errors.
struct CountingStoreVisitor {
    /// Inner visitor that performs the actual storage.
    inner: TroveStoreVisitor,
    /// Shared application state for updating job progress.
    state: Arc<AppState>,
    /// Provider domain name.
    domain: String,
    /// Collected retrieval failures (documents that could not be downloaded).
    retrieval_errors: Arc<Mutex<Vec<RetrievalFailure>>>,
}

impl<S: Source<Error = HttpSourceError> + Debug> RetrievedVisitor<S> for CountingStoreVisitor {
    type Error = TroveStoreError;
    type Context = ();

    async fn visit_context(
        &self,
        context: &RetrievalContext<'_>,
    ) -> Result<Self::Context, Self::Error> {
        <TroveStoreVisitor as RetrievedVisitor<S>>::visit_context(&self.inner, context).await
    }

    async fn visit_advisory(
        &self,
        context: &Self::Context,
        result: Result<RetrievedAdvisory, RetrievalError<DiscoveredAdvisory, S>>,
    ) -> Result<(), Self::Error> {
        match result {
            Err(err) => {
                let url = err.url().to_string();
                let error = format!("{err}");
                let RetrievalError::Source { err: source, .. } = &err;
                let missing = is_not_found(source);
                tracing::warn!("Failed to retrieve {url}: {error}");
                self.retrieval_errors.lock().push(RetrievalFailure {
                    url,
                    error,
                    missing,
                });
            }
            Ok(advisory) => {
                <TroveStoreVisitor as RetrievedVisitor<S>>::visit_advisory(
                    &self.inner,
                    context,
                    Ok(advisory),
                )
                .await?;
            }
        }
        self.state.increment_job_synced(&self.domain).await;
        Ok(())
    }
}

/// Reports distribution progress to the job status as the walker processes each distribution.
pub(crate) struct JobProgress {
    /// Shared application state for updating job progress.
    pub(crate) state: Arc<AppState>,
    /// Provider domain name.
    pub(crate) domain: String,
    /// Total number of distributions accepted by the filter.
    pub(crate) distributions_total: Arc<AtomicU64>,
}

/// No-op progress bar — individual ticks are handled by the counting visitors.
pub(crate) struct JobProgressBar;

impl ProgressBar for JobProgressBar {
    async fn increment(&mut self, _work: usize) {}
    async fn finish(self) {}
    async fn set_message(&mut self, _msg: String) {}
}

impl Progress for JobProgress {
    type Instance = JobProgressBar;

    fn start(&self, work: usize) -> Self::Instance {
        let state = self.state.clone();
        let domain = self.domain.clone();
        let distributions_total = self.distributions_total.load(Ordering::Relaxed);
        tokio::spawn(async move {
            state
                .start_distribution(&domain, work, distributions_total)
                .await;
        });
        JobProgressBar
    }
}

/// Downloads new and changed CSAF documents from a provider into the worktree.
///
/// Returns a list of documents that could not be retrieved (e.g. due to HTTP errors).
/// These are collected instead of aborting the sync so that remaining documents can
/// still be processed.
///
/// This does not advance the persisted `since` token. The caller must do that, using
/// [`SyncResult::started_at`], only after the whole pipeline completed successfully.
pub async fn sync_provider(
    state: &Arc<AppState>,
    source: &AppSource,
    worktree_dir: &Path,
) -> Result<SyncResult> {
    let domain = &source.domain;
    // taken before fetching, so that documents changed during the walk are picked up next time
    let started_at = OffsetDateTime::now_utc();

    let mut sync_state = state.storage.load_sync_state(domain).await?;

    if sync_state.since_token.is_some() {
        let db_count = state.storage.document_count(domain).await?;
        if db_count == 0 {
            tracing::warn!(
                "{domain}: document database is empty but since_token is set; \
                 clearing token to force full sync"
            );
            sync_state.since_token = None;
        }
    }

    let mut retry = HashSet::new();
    if let Some(ref since) = sync_state.since_token {
        retry = state
            .storage
            .retrieval_failures(domain)
            .await?
            .into_iter()
            .map(|failure| failure.url)
            .collect();
        tracing::info!(
            "{domain}: starting incremental sync (since {since}, retrying {} failed documents)",
            retry.len()
        );
    } else {
        tracing::info!("{domain}: starting full sync (no since_token)");
    }

    let user_agent = source
        .user_agent
        .clone()
        .unwrap_or_else(|| concat!("csaf-trove/", env!("CARGO_PKG_VERSION")).to_string());
    let client = reqwest::ClientBuilder::new()
        .user_agent(user_agent)
        .timeout(std::time::Duration::from_secs(30))
        .build()?;
    let fetcher = Fetcher::from(client);
    let (report, metadata) = discover(&fetcher, domain).await;
    if let Err(err) = state.storage.save_metadata_report(domain, report).await {
        tracing::warn!("{domain}: failed to save provider metadata discovery: {err:#}");
    }
    let metadata = metadata?;

    let membership = Arc::new(Mutex::new(DistributionMembership::new()));
    let distribution_sizes = Arc::new(Mutex::new(BTreeMap::new()));

    let retrieval_errors = Arc::new(Mutex::new(Vec::new()));
    let distribution_errors = Arc::new(Mutex::new(Vec::new()));

    let http_source = HttpSource::new(metadata, fetcher.clone(), HttpOptions::default());
    let store = TroveStoreVisitor::new(worktree_dir);
    let counting_store = CountingStoreVisitor {
        inner: store,
        state: state.clone(),
        domain: domain.to_string(),
        retrieval_errors: retrieval_errors.clone(),
    };
    let retriever = RetrievingVisitor::new(http_source.clone(), counting_store);
    let distributions_total = Arc::new(AtomicU64::new(0));

    let de = distribution_errors.clone();
    let skip_dirs = source.skip_directories.clone();
    let dt = distributions_total.clone();
    let mut walker = Walker::new(MembershipSource {
        inner: MeasuredIndexSource {
            inner: http_source,
            fetcher,
            sizes: distribution_sizes.clone(),
        },
        since: sync_state.since_token.map(SystemTime::from),
        retry: Arc::new(retry),
        membership: membership.clone(),
    });
    walker = walker.with_distribution_filter(move |ctx: &DistributionContext| {
        if let DistributionContext::Directory(url) = ctx
            && skip_dirs.iter().any(|s| s == url.as_str())
        {
            tracing::info!("Skipping configured directory distribution {url}");
            return false;
        }
        dt.fetch_add(1, Ordering::Relaxed);
        true
    });

    let dt_err = distributions_total.clone();
    walker
        .with_distribution_error_handler(move |ctx: &DistributionContext, error| match ctx {
            DistributionContext::Feed {
                tlp_label: TlpLabel::Clear,
                ..
            } => Err(error),
            _ => {
                dt_err.fetch_sub(1, Ordering::Relaxed);
                let label = ctx.tlp_label().to_string();
                tracing::warn!("Skipping {label} distribution {}: {error}", ctx.url());
                de.lock().push(RetrievalFailure {
                    url: ctx.url().to_string(),
                    error: format!(
                        "Skipped: {}",
                        format!("{error}")
                            .trim_start_matches("Fetch error: ")
                            .trim_start_matches("Client error: ")
                    ),
                    missing: false,
                });
                Ok(())
            }
        })
        .with_progress(JobProgress {
            state: state.clone(),
            domain: domain.to_string(),
            distributions_total,
        })
        .walk(retriever)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    let retrieval_errors = match Arc::try_unwrap(retrieval_errors) {
        Ok(mutex) => mutex.into_inner(),
        Err(arc) => std::mem::take(&mut *arc.lock()),
    };
    let distribution_errors = match Arc::try_unwrap(distribution_errors) {
        Ok(mutex) => mutex.into_inner(),
        Err(arc) => std::mem::take(&mut *arc.lock()),
    };

    let total_errors = retrieval_errors.len() + distribution_errors.len();
    if total_errors == 0 {
        tracing::info!("Sync complete for {domain}");
    } else {
        tracing::warn!(
            "Sync complete for {domain} with {total_errors} error(s) \
             ({} retrieval, {} distribution)",
            retrieval_errors.len(),
            distribution_errors.len(),
        );
    }

    let membership = std::mem::take(&mut *membership.lock());
    Ok(SyncResult {
        membership,
        distribution_sizes: std::mem::take(&mut *distribution_sizes.lock()),
        retrieval_errors,
        distribution_errors,
        started_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Only a 404 response marks a document as missing.
    #[test]
    fn classifies_not_found() {
        let error = |status| HttpSourceError::Fetcher(fetcher::Error::ClientError(status));
        assert!(is_not_found(&error(StatusCode::NOT_FOUND)));
        assert!(!is_not_found(&error(StatusCode::FORBIDDEN)));
        assert!(!is_not_found(&HttpSourceError::Fetcher(
            fetcher::Error::RateLimited(Duration::from_secs(1))
        )));
    }
}
