use std::collections::HashMap;
use url::Url;

#[derive(Debug, Clone)]
pub struct CandidateChannel {
    pub id: String,
    pub name: String,
    pub group: String,
    pub logo: String,
    pub urls: Vec<String>,
}

pub fn parse_and_merge(
    raw_feeds: &[(String, Option<String>)],
    filter_ipv6: bool,
) -> Vec<CandidateChannel> {
    let mut order: Vec<String> = Vec::new();
    let mut map: HashMap<String, CandidateChannel> = HashMap::new();

    for (content, group_override) in raw_feeds {
        let parsed = parse_single_feed(content, group_override.as_deref(), filter_ipv6);
        for item in parsed {
            if is_noise_group(&item.group) {
                continue;
            }
            let norm_key = normalize_channel_key(&item.name);
            if norm_key.is_empty() {
                continue;
            }
            if let Some(existing) = map.get_mut(&norm_key) {
                for u in item.urls {
                    if !existing.urls.contains(&u) {
                        existing.urls.push(u);
                    }
                }
                if existing.logo.is_empty() && !item.logo.is_empty() {
                    existing.logo = item.logo;
                }
            } else {
                let id = stable_channel_id(&norm_key);
                order.push(norm_key.clone());
                map.insert(
                    norm_key,
                    CandidateChannel {
                        id,
                        name: item.name,
                        group: item.group,
                        logo: item.logo,
                        urls: item.urls,
                    },
                );
            }
        }
    }

    let mut result = Vec::with_capacity(order.len());
    for key in order {
        if let Some(ch) = map.remove(&key) {
            if !ch.urls.is_empty() {
                result.push(ch);
            }
        }
    }
    result
}

struct ParsedItem {
    name: String,
    group: String,
    logo: String,
    urls: Vec<String>,
}

fn parse_single_feed(
    content: &str,
    group_override: Option<&str>,
    filter_ipv6: bool,
) -> Vec<ParsedItem> {
    let trimmed = content.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    if trimmed.contains("#EXTINF") || trimmed.starts_with("#EXTM3U") {
        parse_m3u(trimmed, group_override, filter_ipv6)
    } else {
        parse_diyp_txt(trimmed, group_override, filter_ipv6)
    }
}

fn parse_m3u(
    content: &str,
    group_override: Option<&str>,
    filter_ipv6: bool,
) -> Vec<ParsedItem> {
    let mut items = Vec::new();
    let mut cur_name = String::new();
    let mut cur_group = String::new();
    let mut cur_logo = String::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("#EXTINF") {
            cur_group = extract_attr(line, "group-title").unwrap_or_default();
            cur_logo = extract_attr(line, "tvg-logo").unwrap_or_default();
            if let Some(idx) = line.rfind(',') {
                cur_name = line[idx + 1..].trim().to_string();
            } else {
                cur_name = extract_attr(line, "tvg-name").unwrap_or_default();
            }
            if cur_name.is_empty() {
                cur_name = extract_attr(line, "tvg-name").unwrap_or_default();
            }
        } else if !line.starts_with('#') {
            if is_supported_stream_url(line, filter_ipv6) {
                let name = if cur_name.is_empty() {
                    "未命名频道".to_string()
                } else {
                    cur_name.clone()
                };
                let group = group_override
                    .map(|g| g.to_string())
                    .filter(|g| !g.is_empty())
                    .or_else(|| {
                        let g = clean_group_name(&cur_group);
                        if g.is_empty() {
                            None
                        } else {
                            Some(g)
                        }
                    })
                    .unwrap_or_else(|| infer_group(&name));

                items.push(ParsedItem {
                    name,
                    group,
                    logo: cur_logo.clone(),
                    urls: vec![line.to_string()],
                });
            }
            cur_name.clear();
            cur_group.clear();
            cur_logo.clear();
        }
    }

    items
}

fn parse_diyp_txt(
    content: &str,
    group_override: Option<&str>,
    filter_ipv6: bool,
) -> Vec<ParsedItem> {
    let mut items = Vec::new();
    let mut current_group = group_override.unwrap_or("其他频道").to_string();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.contains("#genre#") {
            if let Some((grp, _)) = line.split_once(',') {
                let cleaned = clean_group_name(grp);
                if !cleaned.is_empty() && group_override.is_none() {
                    current_group = cleaned;
                }
            }
            continue;
        }
        if let Some((raw_name, raw_urls)) = line.split_once(',') {
            let name = raw_name.trim().to_string();
            if name.is_empty() {
                continue;
            }
            let mut valid_urls = Vec::new();
            for candidate in raw_urls.split('#') {
                let u = candidate.trim();
                if is_supported_stream_url(u, filter_ipv6) && !valid_urls.iter().any(|x| x == u) {
                    valid_urls.push(u.to_string());
                }
            }
            if !valid_urls.is_empty() {
                let group = if current_group.is_empty() {
                    infer_group(&name)
                } else {
                    current_group.clone()
                };
                items.push(ParsedItem {
                    name,
                    group,
                    logo: String::new(),
                    urls: valid_urls,
                });
            }
        }
    }

    items
}

fn extract_attr(line: &str, key: &str) -> Option<String> {
    let pattern = format!("{key}=\"");
    let start = line.find(&pattern)? + pattern.len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    Some(rest[..end].trim().to_string())
}

pub fn is_supported_stream_url(raw: &str, filter_ipv6: bool) -> bool {
    let lower = raw.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return false;
    }
    if raw.contains(' ') {
        return false;
    }
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if filter_ipv6 && host.contains(':') {
        return false;
    }
    true
}

fn clean_group_name(raw: &str) -> String {
    let first = raw.split(';').next().unwrap_or(raw).trim();
    first.to_string()
}

fn is_noise_group(group: &str) -> bool {
    group.contains("更新时间") || group.contains("更新公告") || group.contains("免责声明")
}

fn infer_group(name: &str) -> String {
    let upper = name.to_ascii_uppercase();
    if upper.contains("CCTV") || name.contains("央视") || name.contains("CGTN") {
        "央视频道".to_string()
    } else if name.contains("卫视") {
        "卫视频道".to_string()
    } else {
        "其他频道".to_string()
    }
}

pub fn normalize_channel_key(name: &str) -> String {
    let mut s = name.trim().to_ascii_lowercase();
    for noise in ["hd", "fhd", "uhd", "4k", "1080p", "720p", "高清", "超清", "标清"] {
        s = s.replace(noise, "");
    }
    s.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '_' | '+' | '[' | ']' | '(' | ')' | '（' | '）'))
        .collect()
}

pub fn stable_channel_id(norm_key: &str) -> String {
    // Deterministic FNV-1a 64-bit hex ID (no extra dependency needed)
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in norm_key.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_m3u_and_dedup_and_ipv6_filter() {
        let m3u = r#"#EXTM3U
#EXTINF:-1 tvg-logo="http://example.com/1.png" group-title="央视频道",CCTV-1 综合 HD
http://1.2.3.4:8080/cctv1.m3u8
#EXTINF:-1 group-title="央视频道",CCTV1 综合
http://[2409:8087::1]/cctv1.m3u8
#EXTINF:-1 group-title="央视频道",CCTV1综合
http://5.6.7.8/cctv1.m3u8
"#;
        let channels = parse_and_merge(&[(m3u.to_string(), None)], true);
        assert_eq!(channels.len(), 1);
        assert_eq!(channels[0].urls.len(), 2);
        assert_eq!(channels[0].group, "央视频道");
        assert_eq!(channels[0].logo, "http://example.com/1.png");
    }

    #[test]
    fn test_parse_diyp_txt() {
        let txt = "卫视频道,#genre#\n湖南卫视,http://a.com/1.m3u8#http://b.com/2.m3u8\n";
        let channels = parse_and_merge(&[(txt.to_string(), None)], true);
        assert_eq!(channels.len(), 1);
        assert_eq!(channels[0].name, "湖南卫视");
        assert_eq!(channels[0].group, "卫视频道");
        assert_eq!(channels[0].urls.len(), 2);
    }
}
