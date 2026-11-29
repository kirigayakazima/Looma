use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static PROXY_CACHE: OnceLock<Mutex<Option<(Instant, Option<String>)>>> = OnceLock::new();

/// Parses Windows Internet Settings `ProxyServer` value (e.g. `127.0.0.1:7890` or
/// `http=127.0.0.1:7890;https=127.0.0.1:7890`) into an HTTP proxy URL.
pub fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let chosen = if trimmed.contains('=') {
        let mut https_val = None;
        let mut http_val = None;
        for part in trimmed.split(';') {
            let part = part.trim();
            if let Some((proto, addr)) = part.split_once('=') {
                let p = proto.trim().to_ascii_lowercase();
                let a = addr.trim();
                if a.is_empty() {
                    continue;
                }
                if p == "https" {
                    https_val = Some(a.to_string());
                } else if p == "http" {
                    http_val = Some(a.to_string());
                }
            }
        }
        https_val.or(http_val)?
    } else {
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("socks") {
            return None;
        }
        trimmed.to_string()
    };

    let normalized = chosen.trim_end_matches('/').to_string();
    if normalized.is_empty() {
        return None;
    }
    if normalized.starts_with("http://") || normalized.starts_with("https://") {
        Some(normalized)
    } else {
        Some(format!("http://{normalized}"))
    }
}

fn host_port_from_http_url(url: &str) -> Option<String> {
    let stripped = url
        .trim()
        .strip_prefix("http://")
        .or_else(|| url.trim().strip_prefix("https://"))
        .unwrap_or(url.trim());
    let authority = stripped.split('/').next()?.trim();
    if authority.is_empty() {
        None
    } else if authority.contains(':') {
        Some(authority.to_string())
    } else if url.trim().starts_with("https://") {
        Some(format!("{authority}:443"))
    } else {
        Some(format!("{authority}:80"))
    }
}

fn is_proxy_reachable(proxy_url: &str) -> bool {
    let Some(host_port) = host_port_from_http_url(proxy_url) else {
        return false;
    };
    let Ok(addrs) = host_port.to_socket_addrs() else {
        return false;
    };
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(80)).is_ok() {
            return true;
        }
    }
    false
}

/// Checks if `url` points to a loopback endpoint (`127.0.0.1` or `localhost`) and probes TCP reachability.
/// Returns `None` for non-loopback URLs.
pub fn is_loopback_port_open(url: &str, timeout_ms: u64) -> Option<bool> {
    let trimmed = url.trim();
    let default_port = if trimmed.starts_with("https://") { 443 } else { 80 };
    let no_scheme = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .unwrap_or(trimmed);
    let authority = no_scheme.split('/').next()?.trim();
    let lower = authority.to_ascii_lowercase();

    let port = if let Some(rest) = lower.strip_prefix("127.0.0.1") {
        if rest.is_empty() {
            default_port
        } else if let Some(p) = rest.strip_prefix(':') {
            p.parse::<u16>().unwrap_or(default_port)
        } else {
            return None;
        }
    } else if let Some(rest) = lower.strip_prefix("localhost") {
        if rest.is_empty() {
            default_port
        } else if let Some(p) = rest.strip_prefix(':') {
            p.parse::<u16>().unwrap_or(default_port)
        } else {
            return None;
        }
    } else {
        return None;
    };

    let target = format!("127.0.0.1:{port}");
    let Ok(mut addrs) = target.to_socket_addrs() else {
        return Some(false);
    };
    if let Some(addr) = addrs.next() {
        Some(TcpStream::connect_timeout(&addr, Duration::from_millis(timeout_ms)).is_ok())
    } else {
        Some(false)
    }
}

#[cfg(target_os = "windows")]
fn query_windows_registry_proxy() -> Option<String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x08000000;
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";

    let out_enable = Command::new("reg")
        .args(["query", KEY, "/v", "ProxyEnable"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out_enable.status.success() {
        return None;
    }
    let enable_txt = String::from_utf8_lossy(&out_enable.stdout);
    let enabled = enable_txt.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.contains("proxyenable") && (lower.contains("0x1") || line.trim().ends_with('1'))
    });
    if !enabled {
        return None;
    }

    let out_server = Command::new("reg")
        .args(["query", KEY, "/v", "ProxyServer"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out_server.status.success() {
        return None;
    }
    let server_txt = String::from_utf8_lossy(&out_server.stdout);
    for line in server_txt.lines() {
        if let Some(idx) = line.find("REG_SZ") {
            let val = line[idx + "REG_SZ".len()..].trim();
            if let Some(proxy_url) = parse_windows_proxy_server(val) {
                if is_proxy_reachable(&proxy_url) {
                    return Some(proxy_url);
                }
            }
        }
    }
    None
}

#[cfg(not(target_os = "windows"))]
fn query_windows_registry_proxy() -> Option<String> {
    None
}

/// Detects active HTTP/HTTPS proxy from environment variables or Windows system proxy settings.
pub fn detect_system_proxy() -> Option<String> {
    for key in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        if let Ok(val) = std::env::var(key) {
            if let Some(parsed) = parse_windows_proxy_server(&val) {
                if is_proxy_reachable(&parsed) {
                    return Some(parsed);
                }
            }
        }
    }

    let cache = PROXY_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some((checked_at, ref cached)) = *guard {
            if checked_at.elapsed() < Duration::from_secs(20) {
                return cached.clone();
            }
        }
    }

    let detected = query_windows_registry_proxy();
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((Instant::now(), detected.clone()));
    }
    detected
}

/// Builds a pooled `ureq::Agent` respecting Windows system proxy / env proxy when reachable.
pub fn external_agent(timeout_secs: u64) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(4))
        .timeout(Duration::from_secs(timeout_secs));
    if let Some(proxy_url) = detect_system_proxy() {
        if let Ok(proxy) = ureq::Proxy::new(&proxy_url) {
            builder = builder.proxy(proxy);
        }
    }
    builder.build()
}

/// Builds a direct `ureq::Agent` bypassing proxies (ideal for `127.0.0.1` / `localhost`).
pub fn direct_agent(timeout_secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(2))
        .timeout(Duration::from_secs(timeout_secs))
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_windows_proxy_server_formats() {
        assert_eq!(
            parse_windows_proxy_server("127.0.0.1:7890"),
            Some("http://127.0.0.1:7890".to_string())
        );
        assert_eq!(
            parse_windows_proxy_server("http://127.0.0.1:7890/"),
            Some("http://127.0.0.1:7890".to_string())
        );
        assert_eq!(
            parse_windows_proxy_server("http=127.0.0.1:7890;https=127.0.0.1:7891;ftp=127.0.0.1:21"),
            Some("http://127.0.0.1:7891".to_string())
        );
        assert_eq!(parse_windows_proxy_server("socks=127.0.0.1:7890"), None);
        assert_eq!(parse_windows_proxy_server("   "), None);
    }

    #[test]
    fn test_is_loopback_port_open_non_loopback() {
        assert_eq!(is_loopback_port_open("https://api.openai.com/v1", 100), None);
        assert_eq!(is_loopback_port_open("http://192.168.1.5:8081/v1", 100), None);
    }
}
