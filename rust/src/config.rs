use clap::Parser;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Parser, Debug, Clone)]
#[command(name = "iptv-hub", version, about = "Lightweight IPTV Aggregator & Proxy for OpenWrt/ImmortalWrt")]
pub struct AppConfig {
    /// Listen address (e.g. 0.0.0.0:8088)
    #[arg(long, env = "IPTV_HUB_LISTEN", default_value = "0.0.0.0:8088")]
    pub listen: String,

    /// Built-in preset: recommended | cn_ipv4 | overseas | custom_only
    #[arg(long, env = "IPTV_HUB_PRESET", default_value = "recommended")]
    pub preset: String,

    /// Extra custom M3U/TXT subscription URLs (comma or newline separated)
    #[arg(long, env = "IPTV_HUB_CUSTOM_URLS", default_value = "")]
    pub custom_urls: String,

    /// Filter out pure IPv6 literal stream URLs (recommended when LAN/WAN is IPv4-only)
    #[arg(long, env = "IPTV_HUB_FILTER_IPV6", default_value_t = true, action = clap::ArgAction::Set)]
    pub filter_ipv6: bool,

    /// Background refresh & probe interval in minutes (0 disables periodic refresh)
    #[arg(long, env = "IPTV_HUB_REFRESH_MINUTES", default_value_t = 360)]
    pub refresh_minutes: u64,

    /// Maximum concurrent channel probes
    #[arg(long, env = "IPTV_HUB_PROBE_CONCURRENCY", default_value_t = 10)]
    pub probe_concurrency: usize,

    /// Per-URL probe timeout in milliseconds
    #[arg(long, env = "IPTV_HUB_PROBE_TIMEOUT_MS", default_value_t = 4500)]
    pub probe_timeout_ms: u64,

    /// Maximum live backup lines to keep per channel
    #[arg(long, env = "IPTV_HUB_MAX_LINES_PER_CHANNEL", default_value_t = 2)]
    pub max_lines_per_channel: usize,

    /// Maximum candidate lines to probe per channel
    #[arg(long, env = "IPTV_HUB_MAX_CANDIDATES_PER_CHANNEL", default_value_t = 5)]
    pub max_candidates_per_channel: usize,

    /// Maximum total channels to probe per cycle (0 = unlimited)
    #[arg(long, env = "IPTV_HUB_MAX_CHANNELS", default_value_t = 400)]
    pub max_channels: usize,

    /// Runtime cache directory (use /tmp/iptv-hub on routers to protect eMMC/flash)
    #[arg(long, env = "IPTV_HUB_CACHE_DIR", default_value = "/tmp/iptv-hub")]
    pub cache_dir: PathBuf,

    /// Custom User-Agent when fetching feeds and upstream video streams
    #[arg(long, env = "IPTV_HUB_USER_AGENT", default_value = "okhttp/4.12.0")]
    pub user_agent: String,
}

#[derive(Debug, Clone)]
pub struct SourceFeed {
    pub url: String,
    pub group_override: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveLine {
    pub url: String,
    pub latency_ms: u64,
    pub content_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveChannel {
    pub id: String,
    pub name: String,
    pub group: String,
    pub logo: String,
    pub latency_ms: u64,
    pub lines: Vec<LiveLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CachedPlaylist {
    pub updated_at: String,
    pub preset: String,
    pub total_parsed: usize,
    pub total_probed: usize,
    pub channels: Vec<LiveChannel>,
}

impl AppConfig {
    pub fn resolve_feeds(&self) -> Vec<SourceFeed> {
        let mut feeds = Vec::new();

        match self.preset.as_str() {
            "cn_ipv4" => {
                feeds.push(SourceFeed {
                    url: "https://guovin.github.io/iptv-api/ipv4.m3u".to_string(),
                    group_override: None,
                });
                feeds.push(SourceFeed {
                    url: "https://raw.githubusercontent.com/Guovin/iptv-api/gd/output/ipv4/result.m3u"
                        .to_string(),
                    group_override: None,
                });
            }
            "overseas" => {
                for (url, group) in [
                    ("https://iptv-org.github.io/iptv/countries/hk.m3u", "香港频道"),
                    ("https://iptv-org.github.io/iptv/countries/tw.m3u", "台湾频道"),
                    ("https://iptv-org.github.io/iptv/countries/jp.m3u", "日本频道"),
                    ("https://iptv-org.github.io/iptv/countries/kr.m3u", "韩国频道"),
                    ("https://iptv-org.github.io/iptv/countries/uk.m3u", "英国频道"),
                    ("https://iptv-org.github.io/iptv/countries/us.m3u", "美国频道"),
                    ("https://iptv-org.github.io/iptv/languages/zho.m3u", "全球华语"),
                ] {
                    feeds.push(SourceFeed {
                        url: url.to_string(),
                        group_override: Some(group.to_string()),
                    });
                }
            }
            "custom_only" => {}
            _ => {
                // "recommended"
                feeds.push(SourceFeed {
                    url: "https://guovin.github.io/iptv-api/ipv4.m3u".to_string(),
                    group_override: None,
                });
                feeds.push(SourceFeed {
                    url: "https://raw.githubusercontent.com/Guovin/iptv-api/gd/output/ipv4/result.m3u"
                        .to_string(),
                    group_override: None,
                });
                for (url, group) in [
                    ("https://iptv-org.github.io/iptv/countries/hk.m3u", "香港频道"),
                    ("https://iptv-org.github.io/iptv/countries/tw.m3u", "台湾频道"),
                    ("https://iptv-org.github.io/iptv/countries/jp.m3u", "日本频道"),
                    ("https://iptv-org.github.io/iptv/countries/kr.m3u", "韩国频道"),
                    ("https://iptv-org.github.io/iptv/categories/movies.m3u", "国际电影"),
                    ("https://iptv-org.github.io/iptv/categories/sports.m3u", "国际体育"),
                    ("https://iptv-org.github.io/iptv/categories/documentary.m3u", "国际纪录片"),
                    ("https://iptv-org.github.io/iptv/categories/news.m3u", "国际新闻"),
                ] {
                    feeds.push(SourceFeed {
                        url: url.to_string(),
                        group_override: Some(group.to_string()),
                    });
                }
            }
        }

        // Append custom M3U / TXT URLs (comma, whitespace, or newline separated)
        for token in self
            .custom_urls
            .split(|c| c == '\n' || c == '\r' || c == ',' || c == ';')
        {
            let trimmed = token.trim();
            if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                if !feeds.iter().any(|f| f.url == trimmed) {
                    feeds.push(SourceFeed {
                        url: trimmed.to_string(),
                        group_override: None,
                    });
                }
            }
        }

        feeds
    }
}
