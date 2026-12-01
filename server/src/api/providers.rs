use super::{
    auth::verify_bearer_token,
    error::{ApiError, OptionExt},
};
use crate::models::result::SUMMARY_REVISION;
use crate::{
    AppState,
    models::{
        result::{ProfileResults, ProviderDetail, ProviderSummary},
        state::JobPhase,
    },
    storage::versions::RawDocument,
};
use actix_web::{HttpRequest, HttpResponse, web};
use csaf_trove_common::provider_metadata::ProviderMetadataView;
use serde::Deserialize;
use url::Url;

/// Returns all provider summaries as JSON, including placeholders for sources awaiting first sync.
pub async fn list(state: web::Data<AppState>) -> Result<HttpResponse, ApiError> {
    Ok(HttpResponse::Ok().json(list_summaries(&state).await?))
}

/// Lists stored and pending providers using the same rules as the providers page.
pub(crate) async fn list_summaries(state: &AppState) -> Result<Vec<ProviderSummary>, ApiError> {
    let mut providers = state.storage.list_summaries().await?;

    let sources = state.sources.read().await;
    let known: std::collections::HashSet<String> =
        providers.iter().map(|p| p.provider.clone()).collect();

    for (domain, source) in sources.iter() {
        if source.enabled && !known.contains(domain) {
            providers.push(ProviderSummary {
                summary_revision: SUMMARY_REVISION,
                csaf_versions: None,
                checks: Some(Default::default()),
                provider: domain.clone(),
                publisher_name: None,
                validated_at: time::OffsetDateTime::now_utc(),
                document_count: 0,
                profiles: ProfileResults {
                    basic: None,
                    extended: None,
                    full: None,
                },
                signatures: None,
                top_failing_tests: vec![],
                retrieval_errors: 0,
                mirror_on_aggregators: true,
                note: source.note.clone(),
            });
        }
    }

    for p in &mut providers {
        if p.note.is_none() {
            p.note = sources.get(&p.provider).and_then(|s| s.note.clone());
        }
    }

    providers.sort_by(|a, b| a.provider.cmp(&b.provider));
    Ok(providers)
}

/// Returns the detail view (summary + metrics) for a single provider.
pub async fn detail(
    state: web::Data<AppState>,
    domain: web::Path<String>,
) -> Result<HttpResponse, ApiError> {
    let detail = load_detail(&state, domain.into_inner())
        .await?
        .or_not_found()?;
    Ok(HttpResponse::Ok().json(detail))
}

/// Returns the latest provider metadata discovery report without contacting the provider.
pub async fn metadata(
    state: web::Data<AppState>,
    domain: web::Path<String>,
) -> Result<HttpResponse, ApiError> {
    let domain = domain.into_inner();
    if !state.sources.read().await.contains_key(&domain)
        && !state.storage.has_provider_data(&domain)
    {
        return Ok(HttpResponse::NotFound().finish());
    }
    let report = state.storage.load_metadata_report(&domain).await?;
    let configured_url = Url::parse(&domain).is_ok().then_some(domain);
    Ok(HttpResponse::Ok().json(ProviderMetadataView {
        configured_url,
        report,
    }))
}

/// Loads a provider's detail view, or a placeholder for a known source awaiting its first sync.
pub(crate) async fn load_detail(
    state: &AppState,
    domain: String,
) -> Result<Option<ProviderDetail>, ApiError> {
    let sources = state.sources.read().await;
    let source = sources.get(&domain);
    let skip_directories = source
        .map(|s| s.skip_directories.clone())
        .unwrap_or_default();
    let note = source.and_then(|s| s.note.clone());
    let is_known_source = source.is_some();
    drop(sources);
    let detail = state
        .storage
        .provider_detail(&domain, &skip_directories)
        .await?;
    Ok(match detail {
        Some(mut d) => {
            d.note = note;
            Some(d)
        }
        None if is_known_source => {
            let stub = ProviderDetail {
                summary: ProviderSummary {
                    summary_revision: SUMMARY_REVISION,
                    csaf_versions: None,
                    checks: Some(Default::default()),
                    provider: domain,
                    publisher_name: None,
                    validated_at: time::OffsetDateTime::now_utc(),
                    document_count: 0,
                    profiles: ProfileResults {
                        basic: None,
                        extended: None,
                        full: None,
                    },
                    signatures: None,
                    top_failing_tests: vec![],
                    retrieval_errors: 0,
                    mirror_on_aggregators: true,
                    note: None,
                },
                metrics: None,
                history: vec![],
                distributions: vec![],
                note,
            };
            Some(stub)
        }
        None => None,
    })
}

/// Pagination parameters for the sync and document version history endpoints.
#[derive(Debug, Deserialize)]
pub struct HistoryQuery {
    /// Zero-based offset for pagination.
    pub offset: Option<u64>,
    /// Maximum number of results (default 50, max 200).
    pub limit: Option<u64>,
}

/// Returns paginated sync run history for a provider.
pub async fn history(
    state: web::Data<AppState>,
    domain: web::Path<String>,
    query: web::Query<HistoryQuery>,
) -> Result<HttpResponse, ApiError> {
    let domain = domain.into_inner();
    let offset = query.offset.unwrap_or(0);
    let limit = query.limit.unwrap_or(50).min(200);

    let page = state
        .storage
        .provider_history_paginated(&domain, offset, limit)
        .await?
        .or_not_found()?;
    Ok(HttpResponse::Ok().json(page))
}

/// Query parameters for the document listing endpoint.
#[derive(Debug, Deserialize)]
pub struct DocumentsQuery {
    /// Zero-based offset for pagination.
    pub offset: Option<u64>,
    /// Maximum number of results (default 50, max 200).
    pub limit: Option<u64>,
    /// Filter by status: `failing` (errors), `warnings` (warnings or errors),
    /// `passing` (evaluated, without errors or warnings), `errors` (retrieval errors),
    /// `signature-errors`, `parse-errors`, `digest-errors`, `digest-warnings`,
    /// `missing-signatures`, `missing-digests`, `not-evaluated`, or omit for all.
    /// Individual outcomes use `<stage>-<outcome>`, for example `parsing-failed`.
    pub status: Option<String>,
}

/// Returns paginated per-document validation results for a provider.
pub async fn documents(
    state: web::Data<AppState>,
    domain: web::Path<String>,
    query: web::Query<DocumentsQuery>,
) -> Result<HttpResponse, ApiError> {
    let domain = domain.into_inner();
    let offset = query.offset.unwrap_or(0);
    let limit = query.limit.unwrap_or(50).min(200);
    let status = query.status.as_deref();

    let page = state
        .storage
        .load_documents_paginated(&domain, offset, limit, status)
        .await?
        .or_not_found()?;
    Ok(HttpResponse::Ok().json(page))
}

/// Deletes all stored data for a provider (requires Bearer token).
pub async fn delete(
    req: HttpRequest,
    state: web::Data<AppState>,
    domain: web::Path<String>,
) -> Result<HttpResponse, ApiError> {
    let token = state.api_token.as_ref().ok_or(ApiError::Forbidden)?;

    if !verify_bearer_token(&req, token) {
        return Err(ApiError::Unauthorized);
    }

    let domain = domain.into_inner();

    if let Some(job) = state.get_job(&domain).await
        && job.status == JobPhase::Running
    {
        return Err(ApiError::Conflict(
            "sync is running for this provider".into(),
        ));
    }

    let in_sources = state.sources.read().await.contains_key(&domain);
    let has_data = state.storage.has_provider_data(&domain);

    if !in_sources && !has_data {
        return Err(ApiError::NotFound);
    }

    state.storage.delete_provider(&domain).await?;

    state.sources.write().await.remove(&domain);
    state.jobs.write().await.remove(&domain);

    tracing::info!("Deleted provider data for {domain}");
    Ok(HttpResponse::NoContent().finish())
}

/// Returns a single document's validation results by tracking ID.
pub async fn document_detail(
    state: web::Data<AppState>,
    path: web::Path<(String, String)>,
) -> Result<HttpResponse, ApiError> {
    let (domain, tracking_id) = path.into_inner();
    let doc = state
        .storage
        .load_document(&domain, &tracking_id)
        .await?
        .or_not_found()?;
    Ok(HttpResponse::Ok().json(doc))
}

/// Returns the original source text of the current document version.
///
/// This is the full document, so it is gated on the provider's mirrors flag.
pub async fn document_source(
    state: web::Data<AppState>,
    path: web::Path<(String, String)>,
) -> Result<HttpResponse, ApiError> {
    let (domain, tracking_id) = path.into_inner();
    ensure_mirroring_allowed(&state, &domain).await?;
    let source = state
        .storage
        .read_document_raw(&domain, &tracking_id, None, usize::MAX)
        .await?
        .or_not_found()?;
    match source {
        RawDocument::Json(source) => Ok(HttpResponse::Ok()
            .content_type("text/plain; charset=utf-8")
            .body(source)),
        RawDocument::TooLarge { .. } => Ok(HttpResponse::PayloadTooLarge().finish()),
    }
}

/// Returns the displayable content of the current version of a document.
pub async fn document_content(
    state: web::Data<AppState>,
    path: web::Path<(String, String)>,
) -> Result<HttpResponse, ApiError> {
    let (domain, tracking_id) = path.into_inner();
    let content = state
        .storage
        .read_document_content(&domain, &tracking_id)
        .await?
        .or_not_found()?;
    Ok(HttpResponse::Ok().json(content))
}

/// Returns a page of the version history for a specific document, newest first.
pub async fn document_versions(
    state: web::Data<AppState>,
    path: web::Path<(String, String)>,
    query: web::Query<HistoryQuery>,
) -> Result<HttpResponse, ApiError> {
    let (domain, tracking_id) = path.into_inner();
    let offset = query.offset.unwrap_or(0);
    let limit = query.limit.unwrap_or(50).min(200);
    let versions = state
        .storage
        .document_versions(&domain, &tracking_id, offset, limit)
        .await?
        .or_not_found()?;
    Ok(HttpResponse::Ok().json(versions))
}

/// Returns metadata from a historical version of a document.
pub async fn document_version_detail(
    state: web::Data<AppState>,
    path: web::Path<(String, String, String)>,
) -> Result<HttpResponse, ApiError> {
    let (domain, tracking_id, commit_id) = path.into_inner();
    let doc = state
        .storage
        .read_historical_document(&domain, &tracking_id, &commit_id)
        .await?
        .or_not_found()?;
    Ok(HttpResponse::Ok().json(doc))
}

/// Returns 403 when the provider's metadata disallows mirroring.
///
/// A diff exposes raw lines of the full document, so it is gated on
/// `mirror_on_CSAF_aggregators` like the raw JSON resources.
async fn ensure_mirroring_allowed(state: &AppState, domain: &str) -> Result<(), ApiError> {
    if state.storage.mirroring_allowed(domain).await? {
        Ok(())
    } else {
        Err(ApiError::MirroringDisabled)
    }
}

/// Returns a structured diff between a document version and its next newer version.
pub async fn document_diff(
    state: web::Data<AppState>,
    path: web::Path<(String, String, String)>,
) -> Result<HttpResponse, ApiError> {
    let (domain, tracking_id, commit_id) = path.into_inner();
    ensure_mirroring_allowed(&state, &domain).await?;
    let diff = state
        .storage
        .diff_document_versions(&domain, &tracking_id, &commit_id)
        .await?
        .or_not_found()?;
    Ok(HttpResponse::Ok().json(diff))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AppState,
        models::source::Source,
        pipeline::sync::RetrievalFailure,
        storage::{
            ProviderInfo,
            git_repo::{commit_all, prepare_worktree},
        },
    };
    use actix_web::{App, ResponseError, http::StatusCode, test, test::TestRequest, web};
    use csaf_trove_common::provider_metadata::{
        DiscoveryAttempt, DiscoveryMethod, DiscoveryStatus, MetadataReport, MetadataSourceText,
    };
    use std::fs;
    use time::OffsetDateTime;

    /// Direct URL providers expose empty and failed discovery reports before the first sync succeeds.
    #[actix_web::test]
    async fn metadata_returns_latest_report_without_a_successful_sync() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::for_test(dir.path());
        let domain = "https://example.com/provider-metadata.json";
        let source: Source = serde_json::from_value(serde_json::json!({"domain": domain})).unwrap();
        state.sources.write().await.insert(domain.into(), source);
        let app = test::init_service(
            App::new()
                .app_data(web::Data::from(state.clone()))
                .configure(super::super::config),
        )
        .await;
        let response = test::call_service(
            &app,
            TestRequest::get()
                .uri("/providers/unknown.example/metadata")
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        let url = "/providers/https%3A%2F%2Fexample.com%2Fprovider-metadata.json/metadata";
        let request = || TestRequest::get().uri(url).to_request();
        let view: ProviderMetadataView = test::call_and_read_body_json(&app, request()).await;
        assert_eq!(view.configured_url.as_deref(), Some(domain));
        assert!(view.report.is_none());

        let invalid = "  { invalid\n";
        state
            .storage
            .save_metadata_report(
                domain,
                MetadataReport {
                    checked_at: OffsetDateTime::now_utc(),
                    selected: None,
                    source: Some(MetadataSourceText {
                        url: domain.into(),
                        text: invalid.into(),
                    }),
                    attempts: vec![DiscoveryAttempt {
                        method: DiscoveryMethod::ConfiguredUrl,
                        target: domain.into(),
                        status: DiscoveryStatus::Error,
                        message: Some("Invalid provider metadata.".into()),
                        metadata_url: Some(domain.into()),
                        security_txt: None,
                        dns_records: vec![],
                    }],
                },
            )
            .await
            .unwrap();
        let view: ProviderMetadataView = test::call_and_read_body_json(&app, request()).await;
        let report = view.report.unwrap();
        assert_eq!(report.attempts[0].status, DiscoveryStatus::Error);
        assert_eq!(report.source.unwrap().text, invalid);
    }

    /// Provider metadata fixture with the given mirrors flag.
    fn provider_info(mirror_on_aggregators: bool) -> ProviderInfo {
        ProviderInfo {
            canonical_url: "https://example.com/provider-metadata.json".into(),
            publisher_name: "Example".into(),
            publisher_category: "vendor".into(),
            publisher_namespace: "https://example.com".into(),
            role: Some("csaf_provider".into()),
            list_on_aggregators: true,
            mirror_on_aggregators,
            last_updated: "2024-01-01T00:00:00Z".into(),
        }
    }

    /// Source responses preserve the stored bytes, even for invalid JSON, and report missing documents.
    #[actix_web::test]
    async fn source_preserves_original_text() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::for_test(dir.path());
        let work = dir.path().join("work");
        let prepared = prepare_worktree(&state.storage.repo_path("example.com"), &work).unwrap();
        fs::create_dir_all(work.join("example.com")).unwrap();
        let source = "{\n  \"document\": invalid JSON\n}\n";
        fs::write(work.join("example.com/a.json"), source).unwrap();
        commit_all(&prepared, "source").unwrap();
        state
            .storage
            .save_retrieval_errors(
                "example.com",
                &[RetrievalFailure {
                    url: "https://example.com/a.json".into(),
                    error: "test".into(),
                    missing: false,
                }],
            )
            .await
            .unwrap();
        state
            .storage
            .record_versions("example.com", None)
            .await
            .unwrap();
        let app = test::init_service(
            App::new()
                .app_data(web::Data::from(state))
                .configure(super::super::config),
        )
        .await;
        let response = test::call_service(
            &app,
            TestRequest::get()
                .uri("/providers/example.com/document/a/source")
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get("content-type").unwrap(),
            "text/plain; charset=utf-8"
        );
        assert_eq!(test::read_body(response).await.as_ref(), source.as_bytes());
        let response = test::call_service(
            &app,
            TestRequest::get()
                .uri("/providers/example.com/document/missing/source")
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    /// The source endpoint serves the full raw document, so the mirrors flag gates it with 403.
    #[actix_web::test]
    async fn source_forbidden_when_mirroring_disallowed() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::for_test(dir.path());
        state
            .storage
            .save_provider_info("example.com", &provider_info(false))
            .await
            .unwrap();
        let app = test::init_service(
            App::new()
                .app_data(web::Data::from(state))
                .configure(super::super::config),
        )
        .await;
        let response = test::call_service(
            &app,
            TestRequest::get()
                .uri("/providers/example.com/document/a/source")
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    /// Calls the diff handler for `domain` / `tracking_id` / `commit_id`.
    async fn call_diff(
        state: &std::sync::Arc<AppState>,
        domain: &str,
    ) -> Result<HttpResponse, ApiError> {
        document_diff(
            web::Data::from(state.clone()),
            web::Path::from((domain.to_string(), "A-1".to_string(), "abc123".to_string())),
        )
        .await
    }

    /// A provider that disallows mirroring gets 403 on the diff, before any storage lookup.
    #[actix_web::test]
    async fn diff_forbidden_when_mirroring_disallowed() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::for_test(dir.path());
        state
            .storage
            .save_provider_info("a.example", &provider_info(false))
            .await
            .unwrap();

        let err = call_diff(&state, "a.example").await.unwrap_err();
        assert!(matches!(err, ApiError::MirroringDisabled));
        assert_eq!(err.status_code(), StatusCode::FORBIDDEN);
    }

    /// When mirroring is allowed (or no metadata exists), the guard passes and the
    /// missing document surfaces as a plain 404.
    #[actix_web::test]
    async fn diff_passes_guard_when_mirroring_allowed() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::for_test(dir.path());
        state
            .storage
            .save_provider_info("a.example", &provider_info(true))
            .await
            .unwrap();

        let err = call_diff(&state, "a.example").await.unwrap_err();
        assert!(matches!(err, ApiError::NotFound));

        let err = call_diff(&state, "unknown.example").await.unwrap_err();
        assert!(matches!(err, ApiError::NotFound));
    }
}
