//! The Tether server.

pub mod admin;
pub mod api;
pub mod config;
pub mod db;
pub mod ds;
pub mod error;
pub mod limits;
pub mod livekit;
pub mod notify;
pub mod push;
pub mod releases;

use std::{net::SocketAddr, sync::Arc, time::Duration};

use rusqlite::params;
use tokio::net::TcpListener;

use crate::{
    api::AppState,
    config::Config,
    db::Db,
    limits::{Allowance, RateLimiter},
    push::Pusher,
};

/// Build the server's state from its settings, opening the database.
pub fn state(config: Config) -> anyhow::Result<AppState> {
    std::fs::create_dir_all(&config.data_dir)?;
    let db = Db::open(&config.data_dir.join("tether.db"))?;
    let signups = RateLimiter::new(config.signup.per_ip_per_day, Duration::from_secs(24 * 3600));
    let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).build()?;
    let pusher = Pusher::new(&config.push, http.clone())?;
    Ok(AppState {
        db,
        signups,
        all_signups: RateLimiter::new(config.signup.per_hour, Duration::from_secs(3600)),
        links: RateLimiter::new(20, Duration::from_secs(3600)),
        recoveries: RateLimiter::new(20, Duration::from_secs(3600)),
        // A device that was away for long, or is new, asks for a lot at once.
        requests: Allowance::new(3000, 20.0),
        codes: Allowance::new(30, 1.0 / 60.0),
        call_tokens: Allowance::new(120, 0.5),
        uploads: Default::default(),
        streams: Default::default(),
        challenges: Default::default(),
        config: Arc::new(config),
        notifier: Default::default(),
        in_use: Default::default(),
        pusher,
        crypto: Default::default(),
        http,
        releases: Default::default(),
        activity: Default::default(),
        accepted: Default::default(),
        shown: Default::default(),
    })
}

/// How long requests that are underway may take when the server is stopped.
const STOP_WITHIN: Duration = Duration::from_secs(5);

/// Serve until the process is killed.
pub async fn serve(state: AppState, listener: TcpListener) -> anyhow::Result<()> {
    serve_until(state, listener, std::future::pending()).await
}

/// Serve until `stop`, and then finish what's underway.
pub async fn serve_until(
    state: AppState,
    listener: TcpListener,
    stop: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    tokio::spawn(cleanup(state.clone()));
    if let Some(repo) = state.config.updates.github_repo.clone() {
        tokio::spawn(state.releases.clone().watch(repo, state.http.clone()));
    }
    let app = api::router(state).into_make_service_with_connect_info::<SocketAddr>();
    let (stopping, stopped) = tokio::sync::oneshot::channel();
    let stop = async move {
        stop.await;
        let _ = stopping.send(());
    };
    tokio::select! {
        served = axum::serve(listener, app).with_graceful_shutdown(stop) => served?,
        () = async {
            let _ = stopped.await;
            tokio::time::sleep(STOP_WITHIN).await;
        } => tracing::warn!("stopped with requests still underway"),
    }
    Ok(())
}

/// Every hour: drop expired attachments, link codes and login challenges.
async fn cleanup(state: AppState) {
    let mut tick = tokio::time::interval(Duration::from_secs(3600));
    loop {
        tick.tick().await;
        let cutoff = db::now_ms() - i64::from(state.config.quota.blob_days) * 24 * 3600 * 1000;
        let expired = state
            .db
            .call(move |connection| {
                let transaction = connection.transaction()?;
                let expired: Vec<(String, String, i64)> = transaction
                    .prepare(
                        "SELECT blob_id, owner_user_id, size FROM blobs WHERE created_at < ?1 \
                         AND blob_id NOT IN (SELECT picture_blob_id FROM users WHERE picture_blob_id IS NOT NULL) \
                         AND blob_id NOT IN (SELECT picture_blob_id FROM groups WHERE picture_blob_id IS NOT NULL) \
                         AND blob_id NOT IN (SELECT backup_blob_id FROM users WHERE backup_blob_id IS NOT NULL)",
                    )?
                    .query_map(params![cutoff], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                    .collect::<Result<_, _>>()?;
                for (blob_id, owner, size) in &expired {
                    transaction.execute("DELETE FROM blobs WHERE blob_id = ?1", params![blob_id])?;
                    transaction.execute(
                        "UPDATE users SET storage_used = MAX(storage_used - ?2, 0) WHERE user_id = ?1",
                        params![owner, size],
                    )?;
                }
                let now = db::now_ms();
                transaction.execute("DELETE FROM links WHERE expires_at < ?1", params![now])?;
                transaction.execute("DELETE FROM username_holds WHERE until < ?1", params![now])?;
                transaction.execute("DELETE FROM reached WHERE at < ?1", params![now - 30 * 24 * 3600 * 1000])?;
                transaction.execute("DELETE FROM challenges WHERE expires_at < ?1", params![now])?;
                // Items for devices that no longer exist (deleted accounts).
                transaction.execute("DELETE FROM inbox WHERE device_id NOT IN (SELECT device_id FROM devices)", [])?;
                transaction.commit()?;
                Ok(expired)
            })
            .await;
        match expired {
            Ok(expired) => {
                for (blob_id, _, _) in expired {
                    let _ = tokio::fs::remove_file(state.blob_dir().join(blob_id)).await;
                }
            }
            Err(error) => tracing::warn!("cleanup failed: {}", error.body.message),
        }
    }
}
