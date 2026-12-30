mod api;
mod config;
mod parser;
mod probe;
mod proxy;

use api::{build_router, AppState};
use clap::Parser;
use config::AppConfig;
use probe::{build_http_client, load_cache};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::RwLock;
use tracing::{error, info};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .compact()
        .init();

    let cfg = AppConfig::parse();
    info!(
        "starting iptv-hub v{} on {} (preset={}, ipv6_filter={}, refresh={}m, concurrency={})",
        env!("CARGO_PKG_VERSION"),
        cfg.listen,
        cfg.preset,
        cfg.filter_ipv6,
        cfg.refresh_minutes,
        cfg.probe_concurrency
    );

    let client = match build_http_client(&cfg.user_agent) {
        Ok(c) => c,
        Err(e) => {
            error!("failed to build HTTP client: {}", e);
            std::process::exit(1);
        }
    };

    let cached = load_cache(&cfg.cache_dir).await.unwrap_or_default();
    let has_cache = !cached.channels.is_empty();
    if has_cache {
        info!(
            "loaded {} cached live channels (updated_at={})",
            cached.channels.len(),
            cached.updated_at
        );
    }

    let state = Arc::new(AppState {
        cfg: cfg.clone(),
        client,
        started_at: Instant::now(),
        playlist: RwLock::new(cached),
        refreshing: AtomicBool::new(false),
        last_error: RwLock::new(String::new()),
    });

    // Always trigger an initial background refresh on startup (non-blocking)
    state.trigger_refresh().await;

    // Periodic refresh scheduler
    if cfg.refresh_minutes > 0 {
        let sched_state = Arc::clone(&state);
        let interval_secs = cfg.refresh_minutes.saturating_mul(60).max(300);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
            ticker.tick().await; // skip immediate tick
            loop {
                ticker.tick().await;
                info!("scheduled refresh starting...");
                sched_state.trigger_refresh().await;
            }
        });
    }

    let app = build_router(Arc::clone(&state));
    let listener = match TcpListener::bind(&cfg.listen).await {
        Ok(l) => l,
        Err(e) => {
            error!("failed to bind {}: {}", cfg.listen, e);
            std::process::exit(1);
        }
    };

    info!("iptv-hub listening on http://{}", cfg.listen);

    if let Err(e) = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        error!("server exited with error: {}", e);
        std::process::exit(1);
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    info!("shutdown signal received, stopping iptv-hub");
}
