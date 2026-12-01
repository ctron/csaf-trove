use super::{overview::CsafVersions, provider_metadata::ProviderMetadataTab};
use crate::{
    components::{
        alert::{Alert, AlertVariant},
        badge::{Badge, BadgeVariant},
        breadcrumb::{Breadcrumb, BreadcrumbCurrent, BreadcrumbItem},
        content_tabs::{ContentTab, ContentTabs},
        doc_profile_badge::DocProfileBadge,
        document_checks::{CheckSummaryView, DocumentIssuesBadge},
        empty_state::EmptyState,
        pagination::Pagination,
        progress_bar::{ProgressBar, ProgressColor, color_for_pass_rate, format_rate},
        table::{Table, Tbody, Td, Th, Thead},
        tlp_badge::TlpBadge,
    },
    format::{format_bytes, format_number},
    models::{
        DistributionHealth, PaginatedDocuments, ProfileSummary, ProviderDetail, encode_path_segment,
    },
};
use leptos::prelude::*;
use leptos_router::{
    NavigateOptions,
    hooks::{query_signal_with_options, use_params_map},
};

/// Fetches provider detail from the API. Returns `None` for 404 (no sync yet).
async fn fetch_provider(domain: String) -> Result<Option<ProviderDetail>, String> {
    let resp =
        gloo_net::http::Request::get(&format!("/api/providers/{}", encode_path_segment(&domain)))
            .send()
            .await
            .map_err(|e| e.to_string())?;
    if resp.status() == 404 {
        return Ok(None);
    }
    if !resp.ok() {
        return Err(format!("Failed to load provider (HTTP {})", resp.status()));
    }
    resp.json().await.map(Some).map_err(|e| e.to_string())
}

/// Provider detail page with grouped cards, content tabs, and documents table.
#[component]
pub fn ProviderPage() -> impl IntoView {
    let params = use_params_map();
    let domain = move || params.read().get("domain").unwrap_or_default();

    let detail = LocalResource::new(move || {
        let d = domain();
        async move { fetch_provider(d).await }
    });

    view! {
        <div>
            <Breadcrumb>
                <BreadcrumbItem href=Signal::derive(|| "/".to_string())>"Providers"</BreadcrumbItem>
                <BreadcrumbCurrent>{move || domain()}</BreadcrumbCurrent>
            </Breadcrumb>

            <Suspense fallback=|| view! { <p class="text-gray-500 dark:text-gray-400 text-center py-12">"Loading..."</p> }>
                {move || detail.get().map(|result| match result {
                    Ok(Some(d)) => view! { <ProviderDetailView detail=d /> }.into_any(),
                    Ok(None) => view! {
                        <EmptyState
                            title="No data available yet".to_string()
                            message="This provider has not been synced yet. Data will appear here after the first successful sync.".to_string()
                            action_href=format!("/sync/{}", encode_path_segment(&domain()))
                            action_label="View Sync Status".to_string()
                        />
                    }.into_any(),
                    Err(e) => view! { <p class="text-red-500 dark:text-red-400 text-center py-12">{e}</p> }.into_any(),
                })}
            </Suspense>
        </div>
    }
}

/// Renders a single profile row with label, pass rate, progress bar, and counts.
fn profile_row(label: &'static str, profile: Option<ProfileSummary>) -> impl IntoView {
    match profile {
        Some(p) => {
            let pct = p.pass_rate * 100.0;
            let color = color_for_pass_rate(p.pass_rate);
            let rate_label = format_rate(p.pass_rate, 1);
            let detail = format!("{} tests passed \u{00b7} {} tests failed", format_number(p.valid), format_number(p.invalid));
            view! {
                <div class="mb-4 last:mb-0">
                    <div class="flex items-center justify-between mb-1">
                        <span class="text-sm font-medium text-gray-700 dark:text-gray-300">{label}</span>
                        <span class="text-sm font-medium text-gray-700 dark:text-gray-300">{rate_label}</span>
                    </div>
                    <ProgressBar percentage=pct color=color />
                    <p class="text-xs text-gray-500 dark:text-gray-400 mt-1">{detail}</p>
                </div>
            }
            .into_any()
        }
        None => view! {
            <div class="mb-4 last:mb-0">
                <div class="flex items-center justify-between mb-1">
                    <span class="text-sm font-medium text-gray-700 dark:text-gray-300">{label}</span>
                    <span class="text-sm text-gray-400 dark:text-gray-500">"Not evaluated"</span>
                </div>
            </div>
        }
        .into_any(),
    }
}

/// Main detail view with grouped cards, info line, and tabbed content.
#[component]
fn ProviderDetailView(detail: ProviderDetail) -> impl IntoView {
    let note = detail.note;
    let summary = detail.summary;
    let distributions = detail.distributions;
    let tests = summary.top_failing_tests;
    let document_count = summary.document_count;
    let failing_test_count = tests.len() as u64;
    let distribution_count = distributions.len() as u64;
    let provider_url = format!("/providers/{}", encode_path_segment(&summary.provider));
    let domain = summary.provider.clone();

    let (active_tab, set_active_tab) = signal("documents".to_string());

    view! {
        {note.map(|text| view! {
            <div class="mb-6">
                <Alert variant=AlertVariant::Info>{text}</Alert>
            </div>
        })}

        <div class="grid grid-cols-1 gap-6 md:grid-cols-2 lg:grid-cols-3 mb-6">
            // Overview card
            <div class="bg-white rounded-lg shadow-md dark:bg-gray-800 p-6">
                <h2 class="text-sm font-medium text-gray-500 dark:text-gray-400 mb-4">"Overview"</h2>
                <p class="text-4xl font-bold text-gray-800 dark:text-white">{format_number(summary.document_count)}</p>
                <p class="text-sm text-gray-500 dark:text-gray-400 mb-4">"documents"</p>

                <div class="space-y-2 text-sm text-gray-600 dark:text-gray-400">
                    {summary.publisher_name.map(|name| view! {
                        <p><span class="text-gray-500 dark:text-gray-500">"Publisher: "</span><span class="text-gray-700 dark:text-gray-300">{name}</span></p>
                    })}
                    <p><span class="text-gray-500 dark:text-gray-500">"Last synced: "</span><span class="text-gray-700 dark:text-gray-300">{summary.validated_at}</span></p>
                    {(!summary.mirror_on_aggregators).then(|| view! {
                        <p class="flex items-center gap-x-2">
                            <span class="text-gray-500 dark:text-gray-500">"Mirroring: "</span>
                            <Badge variant=BadgeVariant::Warning>"disabled by provider metadata"</Badge>
                        </p>
                    })}
                </div>

                <div class="flex flex-wrap items-center gap-x-4 gap-y-2 mt-4">
                    {[
                        ("Retrieval", "retrieval", summary.checks.as_ref().map(|c| c.retrieval.clone())),
                        ("Parsing", "parsing", summary.checks.as_ref().map(|c| c.parsing.clone())),
                        ("Signatures", "signature", summary.checks.as_ref().map(|c| c.signature.clone())),
                        ("Digests", "digest", summary.checks.as_ref().map(|c| c.digest.clone())),
                    ].into_iter().map(|(label, stage, counts)| view! {
                        <div class="flex flex-wrap items-center gap-1.5">
                            <span class="text-sm text-gray-600 dark:text-gray-400">{label}</span>
                            <CheckSummaryView counts=counts provider_url=provider_url.clone() stage=stage />
                        </div>
                    }).collect::<Vec<_>>()}
                </div>

            </div>

            // Validation card
            <div class="bg-white rounded-lg shadow-md dark:bg-gray-800 p-6">
                <h2 class="text-sm font-medium text-gray-500 dark:text-gray-400 mb-4">"Validation"</h2>
                <p class="text-sm text-gray-500 dark:text-gray-400 mb-4">"Test pass rates for retrieved, parsed documents. Missing integrity checks do not count as failures."</p>
                {profile_row("Basic", summary.profiles.basic.clone())}
                {profile_row("Extended", summary.profiles.extended.clone())}
                {profile_row("Full", summary.profiles.full)}
            </div>

            <div class="bg-white rounded-lg shadow-md dark:bg-gray-800 p-6">
                <h2 class="text-sm font-medium text-gray-500 dark:text-gray-400 mb-4">"CSAF versions"</h2>
                <CsafVersions counts=summary.csaf_versions />
            </div>
        </div>

        // Content tabs
        <ContentTabs>
            <ContentTab
                active=Signal::derive(move || active_tab.get() == "documents")
                count=Signal::derive(move || Some(document_count))
                on_click=Callback::new(move |_| set_active_tab.set("documents".to_string()))
            >"Documents"</ContentTab>
            <ContentTab
                active=Signal::derive(move || active_tab.get() == "tests")
                count=Signal::derive(move || Some(failing_test_count))
                on_click=Callback::new(move |_| set_active_tab.set("tests".to_string()))
            >"Failing Tests"</ContentTab>
            <ContentTab
                active=Signal::derive(move || active_tab.get() == "distributions")
                count=Signal::derive(move || Some(distribution_count))
                on_click=Callback::new(move |_| set_active_tab.set("distributions".to_string()))
            >"Distributions"</ContentTab>
            <ContentTab
                active=Signal::derive(move || active_tab.get() == "discovery")
                on_click=Callback::new(move |_| set_active_tab.set("discovery".to_string()))
            >"Discovery"</ContentTab>
            <ContentTab
                active=Signal::derive(move || active_tab.get() == "metadata")
                on_click=Callback::new(move |_| set_active_tab.set("metadata".to_string()))
            >"Metadata"</ContentTab>
        </ContentTabs>

        // Tab content
        <div>
            {move || {
                let tab = active_tab.get();
                match tab.as_str() {
                    "documents" => view! { <DocumentsTable domain=domain.clone() /> }.into_any(),
                    "distributions" => view! {
                        <DistributionsTable distributions=distributions.clone() />
                    }.into_any(),
                    "metadata" | "discovery" => {
                        let discovery = tab == "discovery";
                        view! { <ProviderMetadataTab domain=domain.clone() discovery=discovery /> }.into_any()
                    }
                    _ => view! { <FailingTestsView tests=tests.clone() /> }.into_any(),
                }
            }}
        </div>
    }
}

/// Displays the top failing tests table, or a success message when empty.
#[component]
fn FailingTestsView(tests: Vec<crate::models::FailingTest>) -> impl IntoView {
    if tests.is_empty() {
        return view! {
            <p class="text-gray-500 dark:text-gray-400 text-center py-12">"No failing tests."</p>
        }
        .into_any();
    }

    view! {
        <Table>
            <Thead>
                <tr>
                    <Th>"Test ID"</Th>
                    <Th>"Count"</Th>
                    <Th>"Severity"</Th>
                </tr>
            </Thead>
            <Tbody>
                {tests.into_iter().map(|t| {
                    let test_id = t.test_id.clone();
                    let variant = match t.severity.as_str() {
                        "error" => BadgeVariant::Danger,
                        "warning" => BadgeVariant::Warning,
                        "info" => BadgeVariant::Info,
                        _ => BadgeVariant::Neutral,
                    };
                    let sev_label = t.severity.clone();
                    view! {
                        <tr>
                            <Td>{test_id}</Td>
                            <Td>{format_number(t.count)}</Td>
                            <Td><Badge variant=variant>{sev_label}</Badge></Td>
                        </tr>
                    }
                }).collect::<Vec<_>>()}
            </Tbody>
        </Table>
    }
    .into_any()
}

/// Renders a pass rate as a colored badge or "n/a".
fn rate_badge(rate: Option<f64>) -> impl IntoView {
    match rate {
        Some(r) => {
            let variant = match color_for_pass_rate(r) {
                ProgressColor::Emerald => BadgeVariant::Success,
                ProgressColor::Amber => BadgeVariant::Warning,
                ProgressColor::Red => BadgeVariant::Danger,
            };
            view! { <Badge variant=variant>{format_rate(r, 1)}</Badge> }.into_any()
        }
        None => view! {
            <span class="text-gray-400 dark:text-gray-500">"n/a"</span>
        }
        .into_any(),
    }
}

/// Renders per-distribution health metrics.
#[component]
fn DistributionsTable(distributions: Vec<DistributionHealth>) -> impl IntoView {
    if distributions.is_empty() {
        return view! {
            <p class="py-12 text-center text-gray-500 dark:text-gray-400">
                "No distribution health data available."
            </p>
        }
        .into_any();
    }

    view! {
        <section aria-label="Distribution health">
            <Table>
                <Thead>
                    <tr>
                        <Th>"Distribution"</Th>
                        <Th><span title="Server-reported size of changes.csv or the ROLIE feed (Content-Length), when available.">"Downloaded"</span></Th>
                        <Th><span title="Size of changes.csv or the ROLIE feed after HTTP decompression, before parsing.">"Decoded"</span></Th>
                        <Th>"Documents"</Th>
                        <Th>"Basic"</Th>
                        <Th>"Extended"</Th>
                        <Th>"Full"</Th>
                        <Th>"Document Issues"</Th>
                    </tr>
                </Thead>
                <Tbody>
                    {distributions.into_iter().map(|d| {
                        let kind_label = match d.kind.as_str() {
                            "rolie" => "ROLIE",
                            _ => "Directory",
                        };
                        let tlp_badges = d.tlp_labels.iter().map(|tlp| {
                            let label = tlp.clone();
                            view! { <TlpBadge label=label/> }
                        }).collect::<Vec<_>>();
                        let error_cell = if d.skipped {
                            view! {
                                <Badge variant=BadgeVariant::Neutral>"Skipped"</Badge>
                            }.into_any()
                        } else if let Some(error) = d.distribution_error.clone() {
                            view! {
                                <Badge variant=BadgeVariant::Danger>{error}</Badge>
                            }.into_any()
                        } else {
                            let err_variant = if d.check_issues > 0 {
                                BadgeVariant::Danger
                            } else {
                                BadgeVariant::Success
                            };
                            view! {
                                <Badge variant=err_variant>{format_number(d.check_issues)}</Badge>
                            }.into_any()
                        };
                        view! {
                            <tr>
                                <Td>
                                    <div class="flex items-center gap-2">
                                        <span class="font-medium text-gray-700 dark:text-gray-300">{d.label.clone()}</span>
                                        <Badge variant=BadgeVariant::Info>{kind_label}</Badge>
                                        {tlp_badges}
                                    </div>
                                </Td>
                                <Td>{resource_size(d.download_size_bytes)}</Td>
                                <Td>{resource_size(d.decoded_size_bytes)}</Td>
                                <Td>{format_number(d.document_count)}</Td>
                                <Td>{rate_badge(d.basic_pass_rate)}</Td>
                                <Td>{rate_badge(d.extended_pass_rate)}</Td>
                                <Td>{rate_badge(d.full_pass_rate)}</Td>
                                <Td>{error_cell}</Td>
                            </tr>
                        }
                    }).collect::<Vec<_>>()}
                </Tbody>
            </Table>
        </section>
    }
    .into_any()
}

/// Renders an index size, retaining exact bytes in the tooltip.
fn resource_size(bytes: Option<u64>) -> impl IntoView {
    view! {
        <span class="whitespace-nowrap" title=bytes.map(|n| format!("{} bytes", format_number(n)))>
            {bytes.map(format_bytes).unwrap_or_else(|| "—".into())}
        </span>
    }
}

/// Fetches paginated documents from the API.
async fn fetch_documents(
    domain: String,
    offset: u64,
    limit: u64,
    status: Option<String>,
) -> Result<PaginatedDocuments, String> {
    let mut url = format!(
        "/api/providers/{}/document?offset={offset}&limit={limit}",
        encode_path_segment(&domain)
    );
    if let Some(s) = &status {
        url.push_str(&format!("&status={s}"));
    }
    let resp = gloo_net::http::Request::get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(format!("Failed to load documents ({})", resp.status()));
    }
    resp.json().await.map_err(|e| e.to_string())
}

/// Paginated documents table with compact status filtering.
#[component]
fn DocumentsTable(domain: String) -> impl IntoView {
    let nav = NavigateOptions {
        scroll: false,
        ..Default::default()
    };
    let (offset_param, set_offset_param) = query_signal_with_options::<u64>("offset", nav.clone());
    let offset = Signal::derive(move || offset_param.get().unwrap_or(0));

    let (status_param, set_status_param) = query_signal_with_options::<String>("status", nav);
    let status_filter = Signal::derive(move || status_param.get());

    let limit = 10u64;
    let domain = StoredValue::new(domain);

    let docs = LocalResource::new(move || {
        let d = domain.get_value();
        let o = offset.get();
        let s = status_filter.get();
        async move { fetch_documents(d, o, limit, s).await }
    });

    view! {
        <div class="mt-6 md:flex md:items-center md:justify-between">
            <label class="flex items-center gap-3 text-sm text-gray-700 dark:text-gray-300 mb-4">
                "Filter documents"
                <select
                    class="rounded border border-gray-300 dark:border-gray-600 bg-white dark:bg-gray-800 px-2 py-1"
                    prop:value=move || status_filter.get().unwrap_or_default()
                    on:change=move |event| {
                        let value = event_target_value(&event);
                        set_status_param.set((!value.is_empty()).then_some(value));
                        set_offset_param.set(None);
                    }
                >
                    <option value="">"All"</option>
                    <option value="failing">"Errors"</option>
                    <option value="warnings">"Warnings & Errors"</option>
                    <option value="passing">"Passing"</option>
                    <option value="document-issues">"Document Issues"</option>
                    <option value="not-evaluated">"Not Evaluated"</option>
                    {move || status_filter.get()
                        .filter(|status| !["", "failing", "warnings", "passing", "document-issues", "not-evaluated"].contains(&status.as_str()))
                        .map(|status| {
                            let label = format!("Selected: {}", status.replace(['-', '_'], " "));
                            view! { <option value=status>{label}</option> }
                        })}
                </select>
            </label>
        </div>

        <Transition fallback=|| view! { <p class="text-gray-500 dark:text-gray-400 text-center py-12">"Loading documents..."</p> }>
            {move || docs.get().map(|result| match result {
                Ok(page) => {
                    let total = page.total;
                    let count = page.items.len() as u64;
                    let d = domain.get_value();
                    view! {
                        <Table>
                            <Thead>
                                <tr>
                                    <Th>"Tracking ID"</Th>
                                    <Th>"Title"</Th>
                                    <Th>"CSAF"</Th>
                                    <Th>"Basic"</Th>
                                    <Th>"Extended"</Th>
                                    <Th>"Full"</Th>
                                    <Th>"Document Issues"</Th>
                                    <Th>"Versions"</Th>
                                </tr>
                            </Thead>
                            <Tbody>
                                {page.items.into_iter().map(|doc| {
                                    let href = format!("/providers/{}/documents/{}", encode_path_segment(&d), doc.tracking_id);
                                    let tid = doc.tracking_id.clone();
                                    let title = doc.title.clone();
                                    view! {
                                        <tr>
                                            <Td>
                                                <a href={href}>{tid}</a>
                                            </Td>
                                            <Td class="truncate max-w-xs">{title}</Td>
                                            <Td>{doc.csaf_version.map(|version| view! { <Badge variant=BadgeVariant::Neutral>{version}</Badge> })}</Td>
                                            <Td><DocProfileBadge detail=doc.profiles.basic /></Td>
                                            <Td><DocProfileBadge detail=doc.profiles.extended /></Td>
                                            <Td><DocProfileBadge detail=doc.profiles.full /></Td>
                                            <Td><DocumentIssuesBadge checks=doc.checks /></Td>
                                            <Td>{if doc.version_count > 1 {
                                                view! { <Badge variant=BadgeVariant::Neutral>{format_number(u64::from(doc.version_count))}</Badge> }.into_any()
                                            } else {
                                                view! { <span /> }.into_any()
                                            }}</Td>
                                        </tr>
                                    }
                                }).collect::<Vec<_>>()}
                            </Tbody>
                        </Table>

                        <Pagination
                            offset=offset
                            limit=limit
                            total=total
                            count=count
                            on_change=Callback::new(move |new_offset: u64| {
                                set_offset_param.set(if new_offset == 0 { None } else { Some(new_offset) });
                            })
                        />
                    }.into_any()
                }
                Err(e) => view! { <p class="text-red-500 dark:text-red-400 text-center py-12">{e}</p> }.into_any(),
            })}
        </Transition>
    }
}
