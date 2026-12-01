use super::*;
use std::{collections::BTreeMap, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::{JoinHandle, spawn},
    time::timeout,
};

/// Valid metadata with intentional spacing and an extension ignored by the model.
const ORIGINAL: &str = r#"{
    "canonical_url": "https://example.com/provider-metadata.json",
    "last_updated": "2026-11-24T10:20:30Z",
    "metadata_version": "2.0",
    "publisher": {"category":"vendor", "name":"Example", "namespace":"https://example.com"},
    "example_extension": true
 }
"#;

/// Valid security.txt with no usable HTTPS CSAF entry.
const SECURITY_TXT: &str = "Contact: mailto:security@example.com\nExpires: 2099-12-31T23:59:59Z\n";

/// Serves canned responses and reports exactly which paths were requested.
async fn fixture(
    responses: &[(&'static str, &'static str, &'static str)],
) -> (String, JoinHandle<Vec<String>>) {
    let responses: BTreeMap<_, _> = responses
        .iter()
        .map(|&(path, status, body)| (path, (status, body)))
        .collect();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let task = spawn(async move {
        let mut paths = Vec::new();
        for _ in 0..responses.len() {
            let (mut socket, _) = timeout(Duration::from_secs(5), listener.accept())
                .await
                .unwrap()
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(socket.read_u8().await.unwrap());
            }
            let request = String::from_utf8(request).unwrap();
            let path = request.split_whitespace().nth(1).unwrap();
            let (status, body) = responses[path];
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(response.as_bytes()).await.unwrap();
            paths.push(path.to_string());
        }
        paths.sort();
        paths
    });
    (origin, task)
}

/// Uses local endpoints and keeps test failures bounded.
fn fetcher() -> Fetcher {
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    Fetcher::from(client)
}

/// All domain methods run after a winner is found and supply their individual evidence.
#[tokio::test]
async fn captures_all_domain_methods_and_the_original_response() {
    let (origin, requested) = fixture(&[
        (
            "/.well-known/csaf/provider-metadata.json",
            "200 OK",
            ORIGINAL,
        ),
        ("/.well-known/security.txt", "200 OK", SECURITY_TXT),
        ("/security.txt", "404 Not Found", ""),
    ])
    .await;
    let probes = domain_probes(&fetcher(), &origin, async {
        let mut probe = Probe::new(
            DiscoveryMethod::Dns,
            "csaf.data.security.example.com".into(),
        );
        probe.attempt.dns_records =
            vec!["csaf.data.security.example.com. 60 IN A 192.0.2.1".into()];
        probe.finish(DiscoveryStatus::Error, "DNS target did not respond.")
    })
    .await;
    let (report, selected) = report(probes, OffsetDateTime::now_utc());

    assert_eq!(
        requested.await.unwrap(),
        [
            "/.well-known/csaf/provider-metadata.json",
            "/.well-known/security.txt",
            "/security.txt"
        ]
    );
    assert!(selected.is_ok());
    assert_eq!(report.selected, Some(DiscoveryMethod::WellKnown));
    assert_eq!(report.source.unwrap().text, ORIGINAL);
    assert_eq!(
        report.attempts[1].security_txt.as_deref(),
        Some(SECURITY_TXT)
    );
    assert_eq!(report.attempts[1].status, DiscoveryStatus::Missing);
    assert_eq!(report.attempts[2].status, DiscoveryStatus::Missing);
    assert_eq!(report.attempts[3].status, DiscoveryStatus::Error);
    assert_eq!(report.attempts[3].dns_records.len(), 1);
}

/// A discovery error before a later success determines the sync result and retains invalid source.
#[tokio::test]
async fn earlier_parse_error_takes_precedence_over_later_success() {
    let (origin, requested) = fixture(&[
        ("/bad.json", "200 OK", "{ invalid"),
        ("/good.json", "200 OK", ORIGINAL),
    ])
    .await;
    let fetcher = fetcher();
    let bad = Probe::new(DiscoveryMethod::WellKnown, origin.clone())
        .fetch_metadata(&fetcher, format!("{origin}/bad.json"), true)
        .await;
    let good = Probe::new(DiscoveryMethod::Dns, "example.com".into())
        .fetch_metadata(&fetcher, format!("{origin}/good.json"), true)
        .await;
    let (report, selected) = report([bad, good], OffsetDateTime::now_utc());

    assert!(selected.is_err());
    assert_eq!(report.selected, None);
    assert_eq!(report.source.unwrap().text, "{ invalid");
    assert_eq!(report.attempts[1].status, DiscoveryStatus::Found);
    assert_eq!(requested.await.unwrap().len(), 2);
}

/// Explicit URLs run a single check and treat missing metadata as a sync error.
#[tokio::test]
async fn explicit_url_does_not_run_domain_discovery() {
    let (origin, requested) = fixture(&[("/metadata.json", "404 Not Found", "")]).await;
    let (report, selected) = discover(&fetcher(), &format!("{origin}/metadata.json")).await;

    assert_eq!(requested.await.unwrap(), ["/metadata.json"]);
    assert!(selected.is_err());
    assert_eq!(report.attempts.len(), 1);
    assert_eq!(report.attempts[0].method, DiscoveryMethod::ConfiguredUrl);
    assert_eq!(report.attempts[0].status, DiscoveryStatus::Error);
    assert!(report.source.is_none());
}

/// The first valid HTTPS CSAF reference is used, and a parse error is reported.
#[test]
fn selects_first_https_csaf_entry() {
    let text = format!(
        "{SECURITY_TXT}CSAF: https://example.com/meta.json\nCSAF: https://example.com/other.json\n"
    );
    assert_eq!(
        security_txt_url(&text).unwrap().unwrap().as_str(),
        "https://example.com/meta.json"
    );
    let insecure = format!("{SECURITY_TXT}CSAF: http://example.com/meta.json\n");
    assert!(security_txt_url(&insecure).is_err());
}
