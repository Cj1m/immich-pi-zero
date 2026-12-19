//! Pi Immich server. The bundled web UI is Immich v4.0.0. Responses match that UI, and the matching mobile app, where those clients can see them.
//!
//! HTTP handlers return `Result<_, axum::response::Response>`. Clippy's
//! `result_large_err` lint would require boxing every one of those error
//! responses; the type is the existing handler contract, so the lint is allowed.

#![allow(clippy::result_large_err)]

mod account;
mod activity;
mod admin;
mod albums;
mod browse;
mod clusters;
mod config;
mod db;
mod duplicates;
mod edits;
mod exif_meta;
mod http;
mod http_account;
mod http_activity;
mod http_admin;
mod http_browse;
mod http_clusters;
mod http_config;
mod http_duplicates;
mod http_libraries;
mod http_media;
mod http_memories;
mod http_oauth;
mod http_partners;
mod http_people;
mod http_pin;
mod http_plugins;
mod http_search;
mod http_shares;
mod http_tags;
mod http_users;
mod http_workflows;
mod libraries;
mod media;
mod memories;
mod ml;
mod oauth;
mod partners;
mod people;
mod pin;
mod plugins;
mod seal;
mod shares;
mod spool;
mod store;
mod sync;
mod system_config;
mod tags;
mod thumbs;
mod users;
mod vision;
mod web;
mod workflows;

use std::net::SocketAddr;

pub use config::{Config, S3Config, StartupError};
pub use db::App;
#[doc(hidden)]
pub use exif_meta::{embed_exif, ExifFixture};
pub use http::router;

/// Open the database, create the first admin when the server has no User, and serve HTTP.
pub fn run() -> Result<(), StartupError> {
    let config = Config::from_env()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| StartupError::Io(std::io::Error::other(error)))?;
    runtime.block_on(async move {
        let app = App::prepare(&config).await?;
        let jobs = app.clone();
        tokio::spawn(async move {
            memories::nightly_loop(jobs).await;
        });
        let resume = app.clone();
        tokio::spawn(async move {
            resume.resume_spooled_uploads().await;
        });
        let pending = app.clone();
        tokio::spawn(async move {
            crate::vision::run_pending(&pending).await;
        });
        let address = SocketAddr::new(config.host, config.port);
        let listener = tokio::net::TcpListener::bind(address)
            .await
            .map_err(StartupError::Io)?;
        eprintln!("immich listening on {address}");
        axum::serve(listener, http::router(app))
            .await
            .map_err(StartupError::Io)?;
        Ok(())
    })
}
