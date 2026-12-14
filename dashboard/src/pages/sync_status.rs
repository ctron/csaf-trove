use crate::{
    components::{
        badge::{Badge, BadgeVariant},
        section_heading::SectionHeading,
        sparkline::Sparkline,
        table::{Table, Tbody, Td, Th, Thead},
    },
    format::format_number,
    models::{JobStatus, encode_path_segment},
};
use csaf_trove_common::PipelinePhase;
use leptos::prelude::*;
use std::collections::HashMap;
use wasm_bindgen::{JsCast, prelude::Closure};
use web_sys::{CloseEvent, MessageEvent, WebSocket};

/// Formats a duration in seconds as a human-readable string.
fn format_duration(seconds: Option<f64>) -> String {
    match seconds {
        None => "-".to_string(),
        Some(s) => {
            let duration = std::time::Duration::from_secs_f64(s);
            csaf_trove_common::format_duration_hms(duration, false)
        }
    }
}

/// Formats a coarse relative time like "5m ago" from an ISO 8601 timestamp.
pub(crate) fn format_relative_time(timestamp: &str, now_ms: f64) -> String {
    let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(timestamp) else {
        return timestamp.to_string();
    };

    let ts_ms = parsed.timestamp_millis() as f64;
    let diff_seconds = ((now_ms - ts_ms) / 1000.0).max(0.0) as u64;

    let days = diff_seconds / 86400;
    let hours = (diff_seconds % 86400) / 3600;
    let minutes = (diff_seconds % 3600) / 60;

    if days > 0 {
        format!("{days}d {hours}h ago")
    } else if hours > 0 {
        format!("{hours}h {minutes}m ago")
    } else if minutes > 0 {
        format!("{minutes}m ago")
    } else {
        "just now".to_string()
    }
}

/// Formats progress with a question mark when its total is unknown.
fn format_counts(current: u64, total: u64) -> String {
    let total = if total > 0 {
        format_number(total)
    } else {
        "?".to_string()
    };
    format!("{} / {total}", format_number(current))
}

/// Formats the progress column based on the current phase and document counts.
fn format_progress(job: &JobStatus) -> String {
    let current = match job.phase {
        Some(PipelinePhase::Sync) => job.documents_synced,
        Some(PipelinePhase::Validate) => job.documents_validated,
        Some(_) => job.phase_current,
        None => job.documents_total,
    };

    let has_distribution_progress = matches!(
        job.phase,
        Some(PipelinePhase::Sync) | Some(PipelinePhase::Validate)
    );

    if has_distribution_progress && job.distribution_index > 0 {
        format!(
            "{} ({})",
            format_counts(job.distribution_index, job.distributions_total),
            format_counts(
                job.distribution_documents_current,
                job.distribution_documents_total
            ),
        )
    } else if job.phase_total > 0
        || job.phase_current > 0
        || !has_distribution_progress && job.phase.is_some()
    {
        format_counts(job.phase_current, job.phase_total)
    } else if job.phase.is_some() || job.documents_total > 0 || current > 0 {
        format_counts(current, job.documents_total)
    } else {
        "-".to_string()
    }
}

/// Renders the phase name in the same style as the other table columns.
fn render_pipeline_phase(job: &JobStatus) -> impl IntoView + use<> {
    let label = job
        .phase
        .as_ref()
        .map(|p| p.as_ref().to_string())
        .unwrap_or_else(|| "-".to_string());

    view! {
        <span class="whitespace-nowrap">{label}</span>
    }
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Preparation and document progress consistently show known and unknown totals.
    #[test]
    fn progress_shows_unknown_totals() {
        let mut job: JobStatus = serde_json::from_value(serde_json::json!({
            "status": "running", "started_at": "2026-10-01T00:00:00Z",
            "phase": "scan_history", "documents_synced": 0,
            "documents_validated": 0, "documents_total": 999,
            "phase_detail": "Scanning Git history (commits)",
            "phase_elapsed_seconds": 12
        }))
        .unwrap();
        assert_eq!(format_progress(&job), "0 / ?");
        job.phase_current = 42;
        assert_eq!(format_progress(&job), "42 / ?");
        job.phase_total = 100;
        assert_eq!(format_progress(&job), "42 / 100");
        job.phase = Some(PipelinePhase::Sync);
        job.phase_current = 0;
        job.phase_total = 0;
        job.documents_total = 0;
        job.documents_synced = 7;
        assert_eq!(format_progress(&job), "7 / ?");
        job.documents_total = 20;
        assert_eq!(format_progress(&job), "7 / 20");
        job.phase = Some(PipelinePhase::Validate);
        job.documents_validated = 3;
        assert_eq!(format_progress(&job), "3 / 20");
        job.distribution_index = 1;
        job.distribution_documents_current = 3;
        assert_eq!(format_progress(&job), "1 / ? (3 / ?)");
        job.distributions_total = 2;
        job.distribution_documents_total = 10;
        assert_eq!(format_progress(&job), "1 / 2 (3 / 10)");
        job.distribution_documents_current = 1_234;
        job.distribution_documents_total = 194_665;
        assert_eq!(format_progress(&job), "1 / 2 (1,234 / 194,665)");
        job.distribution_documents_total = 0;
        assert_eq!(format_progress(&job), "1 / 2 (1,234 / ?)");
    }
}

/// Builds the WebSocket URL from the current page origin.
fn ws_url() -> Option<String> {
    let origin = web_sys::window()?.location().origin().ok()?;
    let ws_origin = if origin.starts_with("https") {
        origin.replacen("https", "wss", 1)
    } else {
        origin.replacen("http", "ws", 1)
    };
    Some(format!("{ws_origin}/api/sync/ws"))
}

/// Opens a WebSocket connection and updates the jobs signal on incoming messages.
///
/// Automatically reconnects after a 2-second delay on close.
pub(crate) fn connect_ws(jobs: RwSignal<HashMap<String, JobStatus>>) {
    let Some(url) = ws_url() else {
        return;
    };

    let Ok(ws) = WebSocket::new(&url) else {
        spawn_reconnect(jobs);
        return;
    };

    let onmessage = Closure::wrap(Box::new(move |e: MessageEvent| {
        if let Some(text) = e.data().as_string()
            && let Ok(data) = serde_json::from_str::<HashMap<String, JobStatus>>(&text)
        {
            jobs.set(data);
        }
    }) as Box<dyn FnMut(MessageEvent)>);
    ws.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
    onmessage.forget();

    let onclose = Closure::wrap(Box::new(move |_: CloseEvent| {
        spawn_reconnect(jobs);
    }) as Box<dyn FnMut(CloseEvent)>);
    ws.set_onclose(Some(onclose.as_ref().unchecked_ref()));
    onclose.forget();
}

/// Schedules a reconnection attempt after a short delay.
fn spawn_reconnect(jobs: RwSignal<HashMap<String, JobStatus>>) {
    wasm_bindgen_futures::spawn_local(async move {
        gloo_timers::future::sleep(std::time::Duration::from_secs(2)).await;
        connect_ws(jobs);
    });
}

#[component]
pub fn SyncStatusPage() -> impl IntoView {
    let jobs = RwSignal::new(HashMap::<String, JobStatus>::new());
    let now_ms = RwSignal::new(js_sys::Date::now());

    connect_ws(jobs);

    wasm_bindgen_futures::spawn_local(async move {
        loop {
            gloo_timers::future::sleep(std::time::Duration::from_secs(60)).await;
            now_ms.set(js_sys::Date::now());
        }
    });

    view! {
        <div>
            <SectionHeading>"Sync Status"</SectionHeading>
            {move || {
                let map = jobs.get();
                if map.is_empty() {
                    view! { <p class="text-gray-500 dark:text-gray-400 text-center py-12">"Waiting for data\u{2026}"</p> }.into_any()
                } else {
                    let global_max = map.values()
                        .flat_map(|j| j.recent_sync_points.iter().map(|p| p.count))
                        .max()
                        .unwrap_or(1);

                    let mut entries: Vec<_> = map.into_iter().collect();
                    entries.sort_by(|a, b| a.0.cmp(&b.0));

                    view! {
                        <Table>
                            <Thead>
                                <tr>
                                    <Th>"Provider"</Th>
                                    <Th>"Status"</Th>
                                    <Th>"Phase"</Th>
                                    <Th>"Progress"</Th>
                                    <Th>"Duration"</Th>
                                    <Th>"Last Run"</Th>
                                    <Th>"History"</Th>
                                    <Th>"Error"</Th>
                                </tr>
                            </Thead>
                            <Tbody>
                                {entries.into_iter().map(|(domain, job)| {
                                    let variant = match job.status.as_str() {
                                        "running" => BadgeVariant::Warning,
                                        "completed" => BadgeVariant::Success,
                                        "failed" => BadgeVariant::Danger,
                                        _ => BadgeVariant::Neutral,
                                    };
                                    let status = job.status.clone();
                                    let phase_view = render_pipeline_phase(&job);
                                    let progress = format_progress(&job);
                                    let (duration_display, duration_title) = match job.status.as_str() {
                                        "running" => (
                                            job.eta.clone().unwrap_or_else(|| "-".to_string()),
                                            "Estimated time remaining",
                                        ),
                                        "completed" | "failed" => (
                                            format_duration(job.duration_seconds),
                                            "Duration of the last run",
                                        ),
                                        _ => ("-".to_string(), ""),
                                    };
                                    let last_run_display = if job.status == "running" {
                                        format_duration(job.duration_seconds)
                                    } else {
                                        job.last_run.as_deref()
                                            .map(|lr| format_relative_time(lr, now_ms.get()))
                                            .unwrap_or_else(|| format_duration(job.duration_seconds))
                                    };
                                    let last_run_title = if job.status == "running" {
                                        String::new()
                                    } else {
                                        job.last_run.clone().unwrap_or_default()
                                    };
                                    let error = job.error.clone().unwrap_or_default();
                                    let domain_display = domain.clone();
                                    let domain_href = format!("/sync/{}", encode_path_segment(&domain));
                                    let points = job.recent_sync_points.clone();
                                    view! {
                                        <tr>
                                            <Td><a href={domain_href}>{domain_display}</a></Td>
                                            <Td><Badge variant=variant>{status}</Badge></Td>
                                            <Td>{phase_view}</Td>
                                            <Td class="whitespace-nowrap">{progress}</Td>
                                            <Td class="whitespace-nowrap"><span title={duration_title}>{duration_display}</span></Td>
                                            <Td class="whitespace-nowrap"><span title={last_run_title}>{last_run_display}</span></Td>
                                            <Td><Sparkline points=points global_max=global_max /></Td>
                                            <Td>{error}</Td>
                                        </tr>
                                    }
                                }).collect::<Vec<_>>()}
                            </Tbody>
                        </Table>
                    }.into_any()
                }
            }}
        </div>
    }
}
