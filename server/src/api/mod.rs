pub mod aggregator;
pub mod auth;
pub mod endpoints;
pub mod error;
pub mod overview;
pub mod providers;
pub mod sync;
pub mod vulnerabilities;
pub mod webhook;

use crate::startup;
use actix_web::web;

/// Registers all API routes under `/api`.
pub fn config(cfg: &mut web::ServiceConfig) {
    cfg.route("/startup", web::get().to(startup::status));
    cfg.route("/endpoints", web::get().to(endpoints::get));
    cfg.route("/overview", web::get().to(overview::get));
    cfg.route(
        "/vulnerabilities/{cve}",
        web::get().to(vulnerabilities::find),
    );
    cfg.service(
        web::scope("/providers")
            .route("", web::get().to(providers::list))
            .route("/{domain}", web::get().to(providers::detail))
            .route("/{domain}", web::delete().to(providers::delete))
            .route("/{domain}/history", web::get().to(providers::history))
            .route("/{domain}/metadata", web::get().to(providers::metadata))
            .route("/{domain}/document", web::get().to(providers::documents))
            .route(
                "/{domain}/document/{tracking_id}",
                web::get().to(providers::document_detail),
            )
            .route(
                "/{domain}/document/{tracking_id}/source",
                web::get().to(providers::document_source),
            )
            .route(
                "/{domain}/document/{tracking_id}/content",
                web::get().to(providers::document_content),
            )
            .route(
                "/{domain}/document/{tracking_id}/versions",
                web::get().to(providers::document_versions),
            )
            .route(
                "/{domain}/document/{tracking_id}/versions/{commit_id}",
                web::get().to(providers::document_version_detail),
            )
            .route(
                "/{domain}/document/{tracking_id}/versions/{commit_id}/diff",
                web::get().to(providers::document_diff),
            ),
    )
    .service(
        web::scope("/sync")
            .route("/status", web::get().to(sync::status))
            .route("/ws", web::get().to(sync::ws))
            .route("/{domain}", web::post().to(sync::trigger))
            .route("/{domain}/revalidate", web::post().to(sync::revalidate)),
    )
    .service(web::scope("/webhook").route("/github", web::post().to(webhook::github)));
}
