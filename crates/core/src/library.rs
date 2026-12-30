use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Error, Debug)]
#[error("网络视频必须使用 HTTPS，且不能包含登录凭据")]
pub struct InvalidMediaUrl;

/// One key per run of digits. In particular, handle S01E9 before S01E10.
pub fn numeric(s: &str) -> Vec<(usize, String)> {
    let mut parts = Vec::new();
    let mut text = s;
    while !text.is_empty() {
        let digits = text.as_bytes()[0].is_ascii_digit();
        let end = text
            .find(|c: char| c.is_ascii_digit() != digits)
            .unwrap_or(text.len());
        let (chunk, tail) = text.split_at(end);
        if digits {
            let value = chunk.trim_start_matches('0');
            parts.push((1 + value.len(), value.to_string()));
        } else {
            parts.push((0, chunk.to_lowercase()));
        }
        text = tail;
    }
    parts
}
pub fn https_url(raw: &str) -> Result<url::Url, InvalidMediaUrl> {
    let u = url::Url::parse(raw).map_err(|_| InvalidMediaUrl)?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.host_str().is_none()
    {
        return Err(InvalidMediaUrl);
    }
    Ok(u)
}

pub fn loopback_url(raw: &str) -> Result<url::Url, InvalidMediaUrl> {
    let u = url::Url::parse(raw).map_err(|_| InvalidMediaUrl)?;
    let loopback = matches!(u.host(), Some(url::Host::Ipv4(ip)) if ip.is_loopback())
        || matches!(u.host(), Some(url::Host::Ipv6(ip)) if ip.is_loopback())
        || u.host_str() == Some("localhost");
    if u.scheme() != "http" || !loopback || !u.username().is_empty() || u.password().is_some() {
        return Err(InvalidMediaUrl);
    }
    Ok(u)
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Comment {
    pub at: f64,
    pub text: String,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_sources() {
        for u in [
            "http://example.org/a",
            "file:///tmp/f",
            "https://user:p@example.org/a",
            "concat:xx",
        ] {
            assert!(https_url(u).is_err());
        }
        assert!(https_url("https://example.org/video.mp4").is_ok());
    }
    #[test]
    fn natural_sort() {
        assert!(numeric("第 2 集") < numeric("第 10 集"));
        assert!(numeric("S1E2") < numeric("S1E10"));
        assert!(numeric("第 9 季 3 集") < numeric("第 10 季 2 集"));
    }
}
