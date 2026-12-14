use crate::{
    components::{
        badge::{Badge, BadgeVariant},
        breadcrumb::{Breadcrumb, BreadcrumbCurrent, BreadcrumbItem},
        content_tabs::{ContentTab, ContentTabs},
        job_phases::{JobPhases, RecordedPhases, format_timestamp},
        pagination::Pagination,
        table::{Table, Tbody, Td, Th, Thead},
    },
    format::format_number,
    models::{JobStatus, encode_path_segment},
    pages::sync_status::connect_ws,
};
use csaf_trove_common::{CommitInfo, Paginated, format_duration_hms};
use leptos::prelude::*;
use leptos_router::{
    NavigateOptions,
    hooks::{query_signal_with_options, use_params_map},
};
use std::{collections::HashMap, time::Duration};

/// Fetches paginated sync history from the API.
async fn fetch_sync_history(
    domain: String,
    offset: u64,
    limit: u64,
) -> Result<Paginated<CommitInfo>, String> {
    let url = format!(
        "/api/providers/{}/history?offset={offset}&limit={limit}",
        encode_path_segment(&domain)
    );
    let resp = gloo_net::http::Request::get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(format!("Failed to load sync history ({})", resp.status()));
    }
    resp.json().await.map_err(|e| e.to_string())
}

/// Formats a recorded total run duration, or a dash when unavailable.
fn format_duration(duration_ms: Option<i64>) -> String {
    duration_ms
        .map(|ms| format_duration_hms(Duration::from_millis(ms.max(0) as u64), false))
        .unwrap_or_else(|| "-".to_string())
}

/// Displays paginated sync run history for a single provider.
#[component]
pub fn SyncDetailPage() -> impl IntoView {
    let params = use_params_map();
    let domain = move || params.read().get("domain").unwrap_or_default();

    let (offset_param, set_offset_param) = query_signal_with_options::<u64>(
        "offset",
        NavigateOptions {
            scroll: false,
            ..Default::default()
        },
    );
    let offset = Signal::derive(move || offset_param.get().unwrap_or(0));
    let limit = 10u64;

    // Sync run whose phases are shown below its history row.
    let expanded = RwSignal::new(None::<String>);
    let history = LocalResource::new(move || {
        let d = domain();
        let o = offset.get();
        async move { fetch_sync_history(d, o, limit).await }
    });

    let (tab_param, set_tab_param) = query_signal_with_options::<String>(
        "tab",
        NavigateOptions {
            scroll: false,
            ..Default::default()
        },
    );
    let history_tab = Signal::derive(move || tab_param.get().as_deref() == Some("history"));

    let jobs = RwSignal::new(HashMap::<String, JobStatus>::new());
    connect_ws(jobs);
    let job = move || jobs.with(|jobs| jobs.get(&domain()).cloned());

    view! {
        <div>
            <Breadcrumb>
                <BreadcrumbItem href=Signal::derive(|| "/sync".to_string())>"Sync Status"</BreadcrumbItem>
                <BreadcrumbCurrent>{move || domain()}</BreadcrumbCurrent>
            </Breadcrumb>

            <ContentTabs>
                <ContentTab
                    active=Signal::derive(move || !history_tab.get())
                    on_click=Callback::new(move |_| set_tab_param.set(None))
                >{move || if job().is_some_and(|job| job.status == "running") { "Current run" } else { "Latest run" }}</ContentTab>
                <ContentTab
                    active=history_tab
                    on_click=Callback::new(move |_| set_tab_param.set(Some("history".to_string())))
                >"History"</ContentTab>
            </ContentTabs>

            <div class:hidden=move || history_tab.get()>
            {move || job().map(|job| {
                let running = job.status == "running";
                let variant = match job.status.as_str() {
                    "running" => BadgeVariant::Warning,
                    "completed" => BadgeVariant::Success,
                    "failed" => BadgeVariant::Danger,
                    _ => BadgeVariant::Neutral,
                };
                let duration = job
                    .duration_seconds
                    .map(|s| format_duration_hms(Duration::from_secs_f64(s.max(0.0)), false))
                    .unwrap_or_else(|| "-".to_string());
                let duration_label = if running { "Running for" } else { "Took" };
                let status = job.status.clone();
                let error = job.error.clone();
                view! {
                    <p class="text-sm text-gray-600 dark:text-gray-300 mb-3">
                        <Badge variant=variant>{status}</Badge>
                        " Started " {format_timestamp(&job.started_at)} " UTC \u{b7} " {duration_label} " " {duration}
                    </p>
                    {error.map(|e| view! { <p role="alert" class="text-red-500 dark:text-red-400 mb-3">{e}</p> })}
                    <JobPhases job=job />
                }.into_any()
            }).unwrap_or_else(|| view! {
                <p class="text-gray-500 dark:text-gray-400 text-center py-12">"No run information available."</p>
            }.into_any())}
            </div>

            <div class:hidden=move || !history_tab.get()>
            <Transition fallback=|| view! { <p class="text-gray-500 dark:text-gray-400 text-center py-12">"Loading..."</p> }>
                {move || history.get().map(|result| match result {
                    Ok(page) => {
                        let total = page.total;
                        let count = page.items.len() as u64;

                        if page.items.is_empty() && page.offset == 0 {
                            return view! {
                                <p class="text-gray-500 dark:text-gray-400 text-center py-12">"No sync history available."</p>
                            }.into_any();
                        }

                        view! {
                            <Table>
                                <Thead>
                                    <tr>
                                        <Th>"#"</Th>
                                        <Th>"Date"</Th>
                                        <Th>"Duration"</Th>
                                        <Th>"Documents Changed"</Th>
                                        <Th>"Missing"</Th>
                                        <Th>"Phases"</Th>
                                    </tr>
                                </Thead>
                                <Tbody>
                                    {page.items.into_iter().map(|entry| {
                                        let ts = entry.timestamp;
                                        let date = format!(
                                            "{:04}-{:02}-{:02} {:02}:{:02}",
                                            ts.year(),
                                            u8::from(ts.month()),
                                            ts.day(),
                                            ts.hour(),
                                            ts.minute(),
                                        );
                                        let variant = if entry.files_changed > 0 {
                                            BadgeVariant::Info
                                        } else {
                                            BadgeVariant::Neutral
                                        };
                                        let missing = entry.documents_missing.map(|missing| {
                                            let variant = if missing > 0 {
                                                BadgeVariant::Warning
                                            } else {
                                                BadgeVariant::Neutral
                                            };
                                            view! { <Badge variant=variant>{format_number(missing)}</Badge> }
                                        });
                                        let id = entry.id.clone();
                                        let toggle_id = id.clone();
                                        let is_expanded = Memo::new(move |_| expanded.with(|e| e.as_ref() == Some(&id)));
                                        let phases = entry.phases;
                                        let has_phases = !phases.is_empty();
                                        view! {
                                            <tr>
                                                <Td>{entry.id}</Td>
                                                <Td class="whitespace-nowrap">{date}</Td>
                                                <Td class="whitespace-nowrap">{format_duration(entry.duration_ms)}</Td>
                                                <Td><Badge variant=variant>{format_number(entry.files_changed as u64)}</Badge></Td>
                                                <Td>{missing.map(IntoAny::into_any).unwrap_or_else(|| "\u{2014}".into_any())}</Td>
                                                <Td>
                                                    {has_phases.then(|| {
                                                        view! {
                                                            <button
                                                                class="px-2 py-1 text-sm text-gray-500 rounded-md dark:hover:bg-gray-800 dark:text-gray-300 hover:bg-gray-100 cursor-pointer"
                                                                aria-expanded=move || is_expanded.get().to_string()
                                                                on:click=move |_| expanded.update(|e| {
                                                                    *e = if e.as_ref() == Some(&toggle_id) { None } else { Some(toggle_id.clone()) };
                                                                })
                                                            >
                                                                {move || if is_expanded.get() { "Hide" } else { "Show" }}
                                                            </button>
                                                        }
                                                    })}
                                                </Td>
                                            </tr>
                                            <Show when=move || is_expanded.get()>
                                                <tr>
                                                    <td colspan="6" class="px-4 py-4 bg-gray-50 dark:bg-gray-800">
                                                        <RecordedPhases phases=phases.clone() />
                                                    </td>
                                                </tr>
                                            </Show>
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
                    Err(e) => view! {
                        <p class="text-red-500 dark:text-red-400 text-center py-12">{e}</p>
                    }.into_any(),
                })}
            </Transition>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::format_duration;

    /// History uses the shared duration format and handles legacy or invalid values.
    #[test]
    fn recorded_duration_display() {
        assert_eq!(format_duration(None), "-");
        assert_eq!(format_duration(Some(-1)), "0s");
        assert_eq!(format_duration(Some(0)), "0s");
        assert_eq!(format_duration(Some(999)), "0s");
        assert_eq!(format_duration(Some(45_000)), "45s");
        assert_eq!(format_duration(Some(135_000)), "2m 15s");
        assert_eq!(format_duration(Some(3_800_000)), "1h 3m 20s");
    }
}
