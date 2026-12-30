use crate::config::{AppConfig, CachedPlaylist};
use crate::probe::{refresh_and_probe, save_cache};
use crate::proxy::{decode_proxy_url, proxy_stream_url};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;
use tracing::{error, info, warn};

pub struct AppState {
    pub cfg: AppConfig,
    pub client: Client,
    pub started_at: Instant,
    pub playlist: RwLock<CachedPlaylist>,
    pub refreshing: AtomicBool,
    pub last_error: RwLock<String>,
}

impl AppState {
    pub async fn trigger_refresh(self: &Arc<Self>) -> bool {
        if self
            .refreshing
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return false;
        }

        let state = Arc::clone(self);
        tokio::spawn(async move {
            let res = refresh_and_probe(&state.cfg, &state.client).await;
            match res {
                Ok(new_pl) => {
                    let old_count = state.playlist.read().await.channels.len();
                    if new_pl.channels.is_empty() && old_count > 0 {
                        let msg = format!(
                            "fail-safe triggered: probe returned 0 alive channels, keeping {} cached channels",
                            old_count
                        );
                        warn!("{}", msg);
                        *state.last_error.write().await = msg;
                    } else {
                        if let Err(e) = save_cache(&state.cfg.cache_dir, &new_pl).await {
                            warn!("save cache warning: {}", e);
                        }
                        *state.playlist.write().await = new_pl;
                        state.last_error.write().await.clear();
                    }
                }
                Err(e) => {
                    error!("refresh failed: {}", e);
                    *state.last_error.write().await = e;
                }
            }
            state.refreshing.store(false, Ordering::SeqCst);
        });

        true
    }
}

pub fn build_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(root_info))
        .route("/api/health", get(api_health))
        .route("/api/channels", get(api_channels))
        .route("/api/refresh", post(api_refresh))
        .route("/live.m3u", get(live_m3u))
        .route("/stream/:id", get(stream_channel))
        .route("/proxy", get(proxy_segment))
        .with_state(state)
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    version: &'static str,
    uptime_secs: u64,
    preset: String,
    refreshing: bool,
    updated_at: String,
    total_parsed: usize,
    total_probed: usize,
    alive_channels: usize,
    alive_lines: usize,
    last_error: String,
}

async fn root_info() -> impl IntoResponse {
    Json(serde_json::json!({
        "service": "iptv-hub",
        "version": env!("CARGO_PKG_VERSION"),
        "endpoints": {
            "health": "/api/health",
            "channels": "/api/channels",
            "m3u": "/live.m3u",
            "refresh": "POST /api/refresh",
            "stream": "/stream/{id}?line=0"
        }
    }))
}

async fn api_health(State(state): State<Arc<AppState>>) -> Json<HealthResponse> {
    let pl = state.playlist.read().await;
    let alive_lines: usize = pl.channels.iter().map(|c| c.lines.len()).sum();
    let last_error = state.last_error.read().await.clone();

    Json(HealthResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        uptime_secs: state.started_at.elapsed().as_secs(),
        preset: state.cfg.preset.clone(),
        refreshing: state.refreshing.load(Ordering::SeqCst),
        updated_at: pl.updated_at.clone(),
        total_parsed: pl.total_parsed,
        total_probed: pl.total_probed,
        alive_channels: pl.channels.len(),
        alive_lines,
        last_error,
    })
}

#[derive(Serialize)]
struct ChannelDto {
    id: String,
    number: usize,
    name: String,
    group: String,
    logo: String,
    latency_ms: u64,
    line_count: usize,
    format: &'static str,
    play_url: String,
}

#[derive(Serialize)]
struct ChannelsResponse {
    updated_at: String,
    refreshing: bool,
    total: usize,
    groups: Vec<String>,
    channels: Vec<ChannelDto>,
}

fn is_channel_hls(lines: &[crate::config::LiveLine]) -> bool {
    if let Some(first) = lines.first() {
        let ct = first.content_type.to_ascii_lowercase();
        if ct.contains("mpegurl") || ct.contains("m3u") {
            return true;
        }
        let path = first
            .url
            .split('?')
            .next()
            .unwrap_or(&first.url)
            .to_ascii_lowercase();
        if path.ends_with(".m3u8") || path.ends_with(".m3u") {
            return true;
        }
    }
    false
}

fn channel_stream_path(id: &str, hls: bool) -> String {
    if hls {
        format!("/stream/{id}.m3u8")
    } else {
        format!("/stream/{id}")
    }
}

async fn api_channels(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Json<ChannelsResponse> {
    let base = request_base_url(&headers, &state.cfg.listen);
    let pl = state.playlist.read().await;

    let mut groups: Vec<String> = Vec::new();
    let mut channels = Vec::with_capacity(pl.channels.len());

    for (idx, ch) in pl.channels.iter().enumerate() {
        if !groups.iter().any(|g| g == &ch.group) {
            groups.push(ch.group.clone());
        }
        let hls = is_channel_hls(&ch.lines);
        let stream_path = channel_stream_path(&ch.id, hls);
        channels.push(ChannelDto {
            id: ch.id.clone(),
            number: idx + 1,
            name: ch.name.clone(),
            group: ch.group.clone(),
            logo: ch.logo.clone(),
            latency_ms: ch.latency_ms,
            line_count: ch.lines.len(),
            format: if hls { "hls" } else { "stream" },
            play_url: format!("{base}{stream_path}"),
        });
    }

    Json(ChannelsResponse {
        updated_at: pl.updated_at.clone(),
        refreshing: state.refreshing.load(Ordering::SeqCst),
        total: channels.len(),
        groups,
        channels,
    })
}

async fn api_refresh(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let started = state.trigger_refresh().await;
    if started {
        info!("manual refresh triggered via API");
        (
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "started": true })),
        )
    } else {
        (
            StatusCode::OK,
            Json(serde_json::json!({ "started": false, "reason": "already_refreshing" })),
        )
    }
}

async fn live_m3u(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let base = request_base_url(&headers, &state.cfg.listen);
    let pl = state.playlist.read().await;

    let mut out = String::with_capacity(pl.channels.len() * 120 + 64);
    out.push_str("#EXTM3U\n");
    for ch in &pl.channels {
        let safe_group = ch.group.replace('"', "");
        let safe_logo = ch.logo.replace('"', "");
        let safe_name = ch.name.replace('\n', " ").replace('\r', "");
        let stream_path = channel_stream_path(&ch.id, is_channel_hls(&ch.lines));
        out.push_str(&format!(
            "#EXTINF:-1 tvg-id=\"{}\" tvg-name=\"{}\" tvg-logo=\"{}\" group-title=\"{}\",{}\n{}{}\n",
            ch.id, safe_name, safe_logo, safe_group, safe_name, base, stream_path
        ));
    }

    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("audio/x-mpegurl; charset=utf-8"),
    );
    resp_headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    (StatusCode::OK, resp_headers, out).into_response()
}

#[derive(Deserialize)]
struct StreamQuery {
    line: Option<usize>,
}

async fn stream_channel(
    State(state): State<Arc<AppState>>,
    Path(raw_id): Path<String>,
    Query(q): Query<StreamQuery>,
    headers: HeaderMap,
) -> Response {
    let id = raw_id
        .trim_end_matches(".m3u8")
        .trim_end_matches(".m3u")
        .trim_end_matches(".ts")
        .trim_end_matches(".flv");

    let lines = {
        let pl = state.playlist.read().await;
        pl.channels
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.lines.clone())
    };

    let Some(lines) = lines else {
        return (StatusCode::NOT_FOUND, "channel not found").into_response();
    };
    if lines.is_empty() {
        return (StatusCode::BAD_GATEWAY, "channel has no live lines").into_response();
    }

    let start_idx = q.line.unwrap_or(0) % lines.len();
    let range_hdr = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    // Try requested line first, then failover across backup lines automatically
    let mut last_err = (StatusCode::BAD_GATEWAY, "all lines failed".to_string());
    for offset in 0..lines.len() {
        let idx = (start_idx + offset) % lines.len();
        let target = &lines[idx].url;
        match proxy_stream_url(&state.client, target, range_hdr.as_deref()).await {
            Ok(resp) => return resp,
            Err(err) => {
                warn!("channel {} line {} failed: {}", id, idx, err.1);
                last_err = err;
            }
        }
    }

    last_err.into_response()
}

#[derive(Deserialize)]
struct ProxyQuery {
    u: String,
}

async fn proxy_segment(
    State(state): State<Arc<AppState>>,
    Query(q): Query<ProxyQuery>,
    headers: HeaderMap,
) -> Response {
    let Some(target) = decode_proxy_url(&q.u) else {
        return (StatusCode::BAD_REQUEST, "invalid proxy target").into_response();
    };
    let range_hdr = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    match proxy_stream_url(&state.client, &target, range_hdr.as_deref()).await {
        Ok(resp) => resp,
        Err(err) => err.into_response(),
    }
}

fn request_base_url(headers: &HeaderMap, fallback_listen: &str) -> String {
    if let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) {
        return format!("http://{host}");
    }
    let cleaned = fallback_listen.replace("0.0.0.0", "127.0.0.1");
    format!("http://{cleaned}")
}
