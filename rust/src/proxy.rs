use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use reqwest::Client;
use std::time::Duration;
use tracing::warn;
use url::Url;

const MAX_MANIFEST_BYTES: usize = 2 * 1024 * 1024;

pub fn encode_proxy_url(target: &str) -> String {
    URL_SAFE_NO_PAD.encode(target.as_bytes())
}

pub fn decode_proxy_url(encoded: &str) -> Option<String> {
    let raw = URL_SAFE_NO_PAD.decode(encoded.as_bytes()).ok()?;
    let s = String::from_utf8(raw).ok()?;
    if is_safe_upstream_url(&s) {
        Some(s)
    } else {
        None
    }
}

pub fn is_safe_upstream_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower = host.to_ascii_lowercase();
    if lower == "localhost" || lower == "127.0.0.1" || lower == "::1" || lower == "[::1]" {
        return false;
    }
    true
}

pub async fn proxy_stream_url(
    client: &Client,
    target_url: &str,
    range_header: Option<&str>,
) -> Result<Response, (StatusCode, String)> {
    let mut req = client.get(target_url);

    if let Some(range) = range_header {
        req = req.header(reqwest::header::RANGE, range);
    }

    let resp = tokio::time::timeout(Duration::from_secs(12), req.send())
        .await
        .map_err(|_| (StatusCode::GATEWAY_TIMEOUT, "upstream connect/header timeout".to_string()))?
        .map_err(|e| (StatusCode::BAD_GATEWAY, format!("upstream connect failed: {e}")))?;

    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    if !status.is_success() && status != StatusCode::PARTIAL_CONTENT {
        return Err((status, format!("upstream returned HTTP {status}")));
    }

    let final_url = resp.url().clone();
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let content_len = resp
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<usize>().ok());

    let looks_like_hls = is_hls_manifest(final_url.as_str(), &content_type)
        && content_len.map(|n| n <= MAX_MANIFEST_BYTES).unwrap_or(true);

    if looks_like_hls {
        let bytes = tokio::time::timeout(Duration::from_secs(10), resp.bytes())
            .await
            .map_err(|_| (StatusCode::GATEWAY_TIMEOUT, "read manifest timeout".to_string()))?
            .map_err(|e| (StatusCode::BAD_GATEWAY, format!("read manifest failed: {e}")))?;

        let text = String::from_utf8_lossy(&bytes);
        if text.trim_start_matches('\u{feff}').trim_start().starts_with("#EXTM3U") {
            let rewritten = rewrite_hls_manifest(&text, &final_url);
            let mut headers = HeaderMap::new();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/vnd.apple.mpegurl; charset=utf-8"),
            );
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
            return Ok((StatusCode::OK, headers, rewritten).into_response());
        } else {
            // Was not actually an M3U8 text; pass the bytes through as-is
            let mut headers = HeaderMap::new();
            if let Ok(hv) = HeaderValue::from_str(&content_type) {
                if !content_type.is_empty() {
                    headers.insert(header::CONTENT_TYPE, hv);
                }
            }
            return Ok((status, headers, bytes).into_response());
        }
    }

    // Zero-copy streaming pass-through for TS / FLV / MP4 / raw live streams
    let mut out_headers = HeaderMap::new();
    for name in [
        header::CONTENT_TYPE,
        header::CONTENT_LENGTH,
        header::ACCEPT_RANGES,
        header::CONTENT_RANGE,
    ] {
        if let Some(val) = resp.headers().get(name.as_str()) {
            if let Ok(s) = val.to_str() {
                if let Ok(hv) = HeaderValue::from_str(s) {
                    out_headers.insert(name, hv);
                }
            }
        }
    }
    if !out_headers.contains_key(header::CONTENT_TYPE) {
        out_headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("video/mp2t"),
        );
    }
    out_headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));

    let body = Body::from_stream(resp.bytes_stream());
    Ok((status, out_headers, body).into_response())
}

fn is_hls_manifest(url: &str, content_type: &str) -> bool {
    let ct = content_type.to_ascii_lowercase();
    if ct.contains("mpegurl") || ct.contains("m3u") {
        return true;
    }
    let path = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
    path.ends_with(".m3u8") || path.ends_with(".m3u")
}

pub fn rewrite_hls_manifest(manifest: &str, base_url: &Url) -> String {
    let mut out = String::with_capacity(manifest.len() + 256);

    for raw_line in manifest.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            out.push('\n');
            continue;
        }
        if line.starts_with('#') {
            if line.contains("URI=\"") {
                out.push_str(&rewrite_tag_uri(line, base_url));
            } else {
                out.push_str(line);
            }
            out.push('\n');
        } else {
            match base_url.join(line) {
                Ok(abs) => {
                    let encoded = encode_proxy_url(abs.as_str());
                    out.push_str("/proxy?u=");
                    out.push_str(&encoded);
                }
                Err(e) => {
                    warn!("failed to resolve HLS segment '{}': {}", line, e);
                    out.push_str(line);
                }
            }
            out.push('\n');
        }
    }

    out
}

fn rewrite_tag_uri(line: &str, base_url: &Url) -> String {
    let mut result = String::with_capacity(line.len() + 64);
    let mut rest = line;

    while let Some(pos) = rest.find("URI=\"") {
        result.push_str(&rest[..pos + 5]);
        let after_quote = &rest[pos + 5..];
        if let Some(end_quote) = after_quote.find('"') {
            let raw_uri = &after_quote[..end_quote];
            if let Ok(abs) = base_url.join(raw_uri) {
                result.push_str("/proxy?u=");
                result.push_str(&encode_proxy_url(abs.as_str()));
            } else {
                result.push_str(raw_uri);
            }
            result.push('"');
            rest = &after_quote[end_quote + 1..];
        } else {
            result.push_str(after_quote);
            return result;
        }
    }

    result.push_str(rest);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hls_rewrite_relative_and_key_uri() {
        let base = Url::parse("https://cdn.example.com/live/cctv1/index.m3u8?token=abc").unwrap();
        let manifest = r#"#EXTM3U
#EXT-X-VERSION:3
#EXT-X-KEY:METHOD=AES-128,URI="key.bin"
#EXTINF:4.0,
seg001.ts
#EXTINF:4.0,
https://other.example.com/seg002.ts
"#;
        let rewritten = rewrite_hls_manifest(manifest, &base);
        let expected_key = encode_proxy_url("https://cdn.example.com/live/cctv1/key.bin");
        let expected_seg1 = encode_proxy_url("https://cdn.example.com/live/cctv1/seg001.ts");
        let expected_seg2 = encode_proxy_url("https://other.example.com/seg002.ts");

        assert!(rewritten.contains(&format!("URI=\"/proxy?u={expected_key}\"")));
        assert!(rewritten.contains(&format!("/proxy?u={expected_seg1}")));
        assert!(rewritten.contains(&format!("/proxy?u={expected_seg2}")));
    }

    #[test]
    fn test_proxy_url_roundtrip_and_ssrf_block() {
        let enc = encode_proxy_url("https://example.com/live.ts");
        assert_eq!(
            decode_proxy_url(&enc).as_deref(),
            Some("https://example.com/live.ts")
        );

        let local = encode_proxy_url("http://127.0.0.1:8088/api/health");
        assert!(decode_proxy_url(&local).is_none());
    }
}
