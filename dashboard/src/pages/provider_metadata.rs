use crate::{
    components::badge::{Badge, BadgeVariant},
    models::encode_path_segment,
};
use csaf_trove_common::provider_metadata::{
    DiscoveryAttempt, DiscoveryMethod, DiscoveryStatus, MetadataSourceText, ProviderMetadataView,
};
use gloo_net::http::Request;
use leptos::prelude::*;
use monaco_leptos::{EditorOptions, MonacoEditor};
use time::format_description::well_known::Rfc3339;

/// Loads the saved report for the Metadata or Discovery tab.
#[component]
pub(super) fn ProviderMetadataTab(
    /// Provider whose report to load.
    domain: String,
    /// Whether to display the discovery outcomes.
    discovery: bool,
) -> impl IntoView {
    let url = format!("/api/providers/{}/metadata", encode_path_segment(&domain));
    let subject = if discovery {
        "discovery results"
    } else {
        "provider metadata"
    };
    let metadata = LocalResource::new(move || {
        let url = url.clone();
        async move {
            let response = Request::get(&url)
                .send()
                .await
                .map_err(|error| error.to_string())?;
            if !response.ok() {
                return Err(format!(
                    "Failed to load {subject} (HTTP {}).",
                    response.status()
                ));
            }
            response
                .json::<ProviderMetadataView>()
                .await
                .map_err(|error| error.to_string())
        }
    });
    view! {
        <Suspense fallback=move || view! {
            <p class="py-12 text-center text-gray-500 dark:text-gray-400">{format!("Loading {subject}…")}</p>
        }>
            {move || metadata.get().map(|result| match result {
                Ok(metadata) if discovery => view! { <DiscoveryContent metadata=metadata /> }.into_any(),
                Ok(metadata) => metadata_content(metadata),
                Err(error) => view! {
                    <p role="alert" class="py-4 text-red-500 dark:text-red-400">{error}</p>
                }.into_any(),
            })}
        </Suspense>
    }
}

/// Displays the original response and distinguishes failed discovery from a pending sync.
fn metadata_content(metadata: ProviderMetadataView) -> AnyView {
    let message = match metadata.report {
        Some(report) => {
            if let Some(source) = report.source {
                return view! { <MetadataEditor source=source invalid=report.selected.is_none() /> }
                    .into_any();
            }
            "Provider metadata source is unavailable."
        }
        None => "Provider metadata will appear after the next sync checks this provider.",
    };
    view! { <p class="py-4 text-sm text-gray-500 dark:text-gray-400">{message}</p> }.into_any()
}

/// Displays the recorded discovery outcomes and their evidence.
#[component]
fn DiscoveryContent(metadata: ProviderMetadataView) -> impl IntoView {
    let direct = metadata.configured_url.is_some();
    let results = match metadata.report {
        Some(report) => {
            let checked_at = report.checked_at.format(&Rfc3339).ok();
            let selected = report.selected;
            view! {
                <section aria-label="Discovery results" class="space-y-4">
                    {checked_at.map(|timestamp| {
                        let datetime = timestamp.clone();
                        view! {
                            <p class="text-right text-sm text-gray-500 dark:text-gray-400">
                                "Checked " <time datetime=datetime>{timestamp}</time>
                            </p>
                        }
                    })}
                    <div class="grid grid-cols-1 gap-6 md:grid-cols-2">
                        {report.attempts.into_iter().map(|attempt| {
                            let used = selected == Some(attempt.method);
                            view! { <DiscoveryResult attempt=attempt used=used /> }
                        }).collect_view()}
                    </div>
                </section>
            }
            .into_any()
        }
        None => view! {
            {metadata.configured_url.map(|url| view! {
                <p class="break-all text-sm">"Configured URL " <code>{url}</code></p>
            })}
            <p class="py-4 text-sm text-gray-500 dark:text-gray-400">
                "Discovery results will appear after the next sync checks this provider."
            </p>
        }
        .into_any(),
    };

    view! {
        <div class="space-y-4">
            {results}
            {direct.then(|| view! {
                <p class="text-sm text-gray-500 dark:text-gray-400">"Domain discovery is not applicable."</p>
            })}
        </div>
    }
}

/// Displays the original provider metadata response in a read-only JSON editor.
#[component]
fn MetadataEditor(source: MetadataSourceText, invalid: bool) -> impl IntoView {
    let error = RwSignal::new(None::<String>);
    let response_url = source.url.clone();
    let mut options = EditorOptions::default();
    options.read_only = true;
    options.aria_label = "Provider metadata source".into();
    view! {
        <section aria-label="Provider metadata source" class="space-y-2">
            <p class="break-all text-sm text-gray-500 dark:text-gray-400">
                "Response from "
                <a href=response_url target="_blank" rel="noopener noreferrer"
                    class="text-blue-600 underline dark:text-blue-400">
                    <code>{source.url}</code>
                </a>
            </p>
            {invalid.then(|| view! {
                <p class="text-sm text-red-500 dark:text-red-400">
                    "This response could not be parsed as provider metadata."
                </p>
            })}
            <MonacoEditor
                language="json"
                initial_value=source.text
                options=options
                style="height: 60vh"
                on_error=move |failure| error.set(Some(format!("Unable to display metadata: {failure}")))
            />
            {move || error.get().map(|message| view! {
                <p role="alert" class="text-red-500 dark:text-red-400">{message}</p>
            })}
        </section>
    }
}

/// Displays a discovery method with its outcome and evidence.
#[component]
fn DiscoveryResult(attempt: DiscoveryAttempt, used: bool) -> impl IntoView {
    let title = match attempt.method {
        DiscoveryMethod::ConfiguredUrl => "Configured URL",
        DiscoveryMethod::WellKnown => "Well-known metadata URL",
        DiscoveryMethod::SecurityTxt => "Well-known security.txt",
        DiscoveryMethod::LegacySecurityTxt => "Root security.txt",
        DiscoveryMethod::Dns => "DNS",
    };
    let (label, variant) = match attempt.status {
        DiscoveryStatus::Found => (
            if used {
                "Used by sync"
            } else {
                "Metadata found"
            },
            BadgeVariant::Success,
        ),
        DiscoveryStatus::Missing => ("Not found", BadgeVariant::Neutral),
        DiscoveryStatus::Error => ("Error", BadgeVariant::Danger),
    };
    let metadata_url = attempt.metadata_url.filter(|url| url != &attempt.target);
    view! {
        <section class="min-w-0 space-y-3 rounded-lg bg-white p-6 shadow-md dark:bg-gray-800">
            <div class="flex flex-wrap items-center justify-between gap-2">
                <h2 class="text-sm font-medium text-gray-500 dark:text-gray-400">{title}</h2>
                <Badge variant=variant>{label}</Badge>
            </div>
            <p class="break-all text-sm"><code>{attempt.target}</code></p>
            {metadata_url.map(|url| view! {
                <p class="break-all text-sm">"Metadata URL " <code>{url}</code></p>
            })}
            {attempt.message.map(|message| view! {
                <p class="break-words text-sm text-gray-600 dark:text-gray-400">{message}</p>
            })}
            {(!attempt.dns_records.is_empty()).then(|| view! {
                <div>
                    <h3 class="mb-1 text-sm font-medium">"DNS records"</h3>
                    <pre class="whitespace-pre-wrap break-all rounded bg-gray-50 p-3 text-xs dark:bg-gray-800">
                        {attempt.dns_records.join("\n")}
                    </pre>
                </div>
            })}
            {attempt.security_txt.map(|text| view! {
                <details>
                    <summary class="cursor-pointer text-sm font-medium">"security.txt contents"</summary>
                    <pre class="mt-1 max-h-80 overflow-auto whitespace-pre-wrap break-all rounded bg-gray-50 p-3 text-xs dark:bg-gray-800">
                        {text}
                    </pre>
                </details>
            })}
        </section>
    }
}
