use crate::config::{AppConfig, CachedPlaylist, LiveChannel, LiveLine};
use crate::parser::{parse_and_merge, CandidateChannel};
use chrono::Local;
use futures_util::StreamExt;
use reqwest::Client;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tracing::{info, warn};

pub fn build_http_client(user_agent: &str) -> reqwest::Result<Client> {
    Client::builder()
        .user_agent(user_agent)
        .danger_accept_invalid_certs(true)
        .redirect(reqwest::redirect::Policy::limited(6))
        .connect_timeout(Duration::from_secs(5))
        .pool_max_idle_per_host(4)
        .build()
}

pub async fn load_cache(cache_dir: &PathBuf) -> Option<CachedPlaylist> {
    let path = cache_dir.join("channels.json");
    let raw = tokio::fs::read_to_string(&path).await.ok()?;
    serde_json::from_str::<CachedPlaylist>(&raw).ok()
}

pub async fn save_cache(cache_dir: &PathBuf, playlist: &CachedPlaylist) -> Result<(), String> {
    tokio::fs::create_dir_all(cache_dir)
        .await
        .map_err(|e| format!("create cache dir failed: {e}"))?;
    let tmp_path = cache_dir.join("channels.json.tmp");
    let dst_path = cache_dir.join("channels.json");
    let data = serde_json::to_vec_pretty(playlist)
        .map_err(|e| format!("serialize cache failed: {e}"))?;
    tokio::fs::write(&tmp_path, data)
        .await
        .map_err(|e| format!("write tmp cache failed: {e}"))?;
    tokio::fs::rename(&tmp_path, &dst_path)
        .await
        .map_err(|e| format!("rename cache failed: {e}"))?;
    Ok(())
}

pub async fn refresh_and_probe(
    cfg: &AppConfig,
    client: &Client,
) -> Result<CachedPlaylist, String> {
    let feeds = cfg.resolve_feeds();
    if feeds.is_empty() {
        return Err("no subscription feeds configured".to_string());
    }

    info!("fetching {} upstream feeds (preset={})", feeds.len(), cfg.preset);

    let mut fetch_tasks = Vec::with_capacity(feeds.len());
    for feed in feeds {
        let cli = client.clone();
        fetch_tasks.push(tokio::spawn(async move {
            let res = cli
                .get(&feed.url)
                .timeout(Duration::from_secs(18))
                .send()
                .await;
            match res {
                Ok(resp) if resp.status().is_success() => match resp.text().await {
                    Ok(body) => Some((body, feed.group_override)),
                    Err(e) => {
                        warn!("read feed {} failed: {}", feed.url, e);
                        None
                    }
                },
                Ok(resp) => {
                    warn!("feed {} returned status {}", feed.url, resp.status());
                    None
                }
                Err(e) => {
                    warn!("fetch feed {} failed: {}", feed.url, e);
                    None
                }
            }
        }));
    }

    let mut raw_feeds = Vec::new();
    for handle in fetch_tasks {
        if let Ok(Some(item)) = handle.await {
            raw_feeds.push(item);
        }
    }

    if raw_feeds.is_empty() {
        return Err("all upstream feeds failed to download".to_string());
    }

    let mut candidates = parse_and_merge(&raw_feeds, cfg.filter_ipv6);
    let total_parsed = candidates.len();
    if cfg.max_channels > 0 && candidates.len() > cfg.max_channels {
        candidates.truncate(cfg.max_channels);
    }
    let total_probed = candidates.len();

    info!(
        "parsed {} unique channels, probing {} with concurrency={}",
        total_parsed, total_probed, cfg.probe_concurrency
    );

    let sem = Arc::new(Semaphore::new(cfg.probe_concurrency.max(1)));
    let timeout = Duration::from_millis(cfg.probe_timeout_ms.max(1500));
    let max_lines = cfg.max_lines_per_channel.max(1);
    let max_candidates = cfg.max_candidates_per_channel.max(1);

    let mut probe_tasks = Vec::with_capacity(candidates.len());
    for (idx, ch) in candidates.into_iter().enumerate() {
        let sem_clone = sem.clone();
        let cli = client.clone();
        probe_tasks.push(tokio::spawn(async move {
            let _permit = sem_clone.acquire_owned().await.ok()?;
            let probed = probe_channel(ch, &cli, timeout, max_lines, max_candidates).await?;
            Some((idx, probed))
        }));
    }

    let mut live_indexed: Vec<(usize, LiveChannel)> = Vec::new();
    for handle in probe_tasks {
        if let Ok(Some(item)) = handle.await {
            live_indexed.push(item);
        }
    }

    // Preserve original channel ordering for predictable grouping
    live_indexed.sort_by_key(|(idx, _)| *idx);
    let channels: Vec<LiveChannel> = live_indexed.into_iter().map(|(_, c)| c).collect();

    let updated_at = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    info!(
        "probe finished: {}/{} channels alive at {}",
        channels.len(),
        total_probed,
        updated_at
    );

    Ok(CachedPlaylist {
        updated_at,
        preset: cfg.preset.clone(),
        total_parsed,
        total_probed,
        channels,
    })
}

async fn probe_channel(
    ch: CandidateChannel,
    client: &Client,
    timeout: Duration,
    max_lines: usize,
    max_candidates: usize,
) -> Option<LiveChannel> {
    let mut alive_lines: Vec<LiveLine> = Vec::new();

    for url in ch.urls.into_iter().take(max_candidates) {
        if let Some(line) = probe_single_url(&url, client, timeout).await {
            alive_lines.push(line);
            if alive_lines.len() >= max_lines {
                break;
            }
        }
    }

    if alive_lines.is_empty() {
        return None;
    }

    alive_lines.sort_by_key(|l| l.latency_ms);
    let best_latency = alive_lines[0].latency_ms;

    Some(LiveChannel {
        id: ch.id,
        name: ch.name,
        group: ch.group,
        logo: ch.logo,
        latency_ms: best_latency,
        lines: alive_lines,
    })
}

async fn probe_single_url(url: &str, client: &Client, timeout: Duration) -> Option<LiveLine> {
    let start = Instant::now();
    let resp = tokio::time::timeout(timeout, client.get(url).send())
        .await
        .ok()?
        .ok()?;

    if !resp.status().is_success() {
        return None;
    }

    let ct = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    // Reject HTML error/hijack pages masquerading as 200 OK
    if ct.contains("text/html") || ct.contains("application/json") || ct.contains("application/xml") {
        return None;
    }

    let looks_like_m3u = url
        .split('?')
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase()
        .ends_with(".m3u8")
        || ct.contains("mpegurl")
        || ct.contains("text/plain");

    // Read the first small chunk within remaining timeout to verify real stream bytes
    let mut stream = resp.bytes_stream();
    let mut buf = Vec::with_capacity(1024);
    let read_deadline = timeout.saturating_sub(start.elapsed()).max(Duration::from_millis(800));

    let read_res = tokio::time::timeout(read_deadline, async {
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.ok()?;
            buf.extend_from_slice(&chunk);
            if buf.len() >= 188 {
                break;
            }
        }
        Some(())
    })
    .await;

    if read_res.is_err() || buf.is_empty() {
        return None;
    }

    if looks_like_m3u {
        let preview = String::from_utf8_lossy(&buf);
        let cleaned = preview.trim_start_matches('\u{feff}').trim_start();
        if !cleaned.starts_with("#EXTM3U") {
            return None;
        }
    } else if buf.len() < 16 {
        return None;
    }

    let latency_ms = start.elapsed().as_millis() as u64;
    Some(LiveLine {
        url: url.to_string(),
        latency_ms,
        content_type: ct,
    })
}
