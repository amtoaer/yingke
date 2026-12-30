use super::{Episode, Media, Show};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum ImportError {
    #[error("文件无法读取")]
    Io(#[from] io::Error),
    #[error("没有找到受支持的视频文件")]
    Empty,
    #[error("片单格式无效，请选择 UTF-8 编码的 M3U 片单")]
    Invalid,
    #[error("网络视频必须使用 HTTPS，且不能包含登录凭据")]
    Url,
}
pub fn video(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "mp4"
            | "mov"
            | "mkv"
            | "webm"
            | "m4v"
            | "ogv"
            | "ts"
            | "avi"
            | "mpeg"
            | "mpg"
            | "flv"
            | "m2ts"
    )
}
fn stem(p: &Path) -> String {
    p.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string()
}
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
/// Playlist URLs are only accepted after the user explicitly selects a local manifest.
pub fn https_url(raw: &str) -> Result<url::Url, ImportError> {
    let u = url::Url::parse(raw).map_err(|_| ImportError::Url)?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.host_str().is_none()
    {
        return Err(ImportError::Url);
    }
    Ok(u)
}

pub fn loopback_url(raw: &str) -> Result<url::Url, ImportError> {
    let u = url::Url::parse(raw).map_err(|_| ImportError::Url)?;
    let loopback = matches!(u.host(), Some(url::Host::Ipv4(ip)) if ip.is_loopback())
        || matches!(u.host(), Some(url::Host::Ipv6(ip)) if ip.is_loopback())
        || u.host_str() == Some("localhost");
    if u.scheme() != "http" || !loopback || !u.username().is_empty() || u.password().is_some() {
        return Err(ImportError::Url);
    }
    Ok(u)
}
pub fn import(path: &Path) -> Result<Show, ImportError> {
    let p = fs::canonicalize(path)?;
    if (!p.is_dir() && !p.is_file()) || p.to_str().is_none() {
        return Err(ImportError::Invalid);
    }
    let (paths, title) = if p.is_dir() {
        let mut paths = fs::read_dir(&p)?
            .flatten()
            .map(|e| e.path())
            .filter(|e| video(e) && e.is_file())
            .collect::<Vec<_>>();
        paths.sort_by_cached_key(|e| (numeric(&stem(e)), e.clone()));
        (
            paths,
            p.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
        )
    } else if video(&p) {
        (vec![p.clone()], stem(&p))
    } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("m3u")) {
        (vec![], stem(&p))
    } else {
        return Err(ImportError::Empty);
    };
    let mut show = Show {
        id: format!("local:{}", p.display()),
        title,
        tags: vec!["本地片库".into()],
        ..Default::default()
    };
    if p.is_file() && paths.is_empty() {
        if p.metadata()?.len() > 2_000_000 {
            return Err(ImportError::Invalid);
        }
        let mut label = None;
        let base = p.parent().ok_or(ImportError::Invalid)?;
        for raw in fs::read_to_string(&p)?
            .trim_start_matches('\u{feff}')
            .lines()
        {
            let line = raw.trim();
            if let Some(x) = line.strip_prefix("#EXTINF:") {
                label = x.split_once(',').map(|(_, t)| t.trim().to_string());
                continue;
            }
            if let Some(x) = line.strip_prefix("#PLAYLIST:") {
                show.title = x.trim().to_string();
                continue;
            }
            if line.starts_with("#EXT-X-") {
                return Err(ImportError::Invalid);
            }
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let n = show.episodes.len() + 1;
            let (key, source) = if line.contains("://") {
                let u = https_url(line)?;
                (
                    format!("{}{}", u.host_str().unwrap_or_default(), u.path()),
                    Media::Https(u.into()),
                )
            } else {
                let file = fs::canonicalize(base.join(line))?;
                if !video(&file) || !file.is_file() {
                    return Err(ImportError::Invalid);
                }
                (file.display().to_string(), Media::File(file))
            };
            show.episodes.push(Episode {
                id: format!("{n}:{key}"),
                title: label
                    .take()
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| format!("第 {n} 集")),
                source,
            });
        }
    }
    for path in paths {
        show.episodes.push(Episode {
            id: path.display().to_string(),
            title: stem(&path),
            source: Media::File(path),
        });
    }
    if show.episodes.is_empty() {
        return Err(ImportError::Empty);
    }
    show.total = show.episodes.len() as u32;
    show.accessible = Some(show.total);
    Ok(show)
}
pub fn local_path(show: &Show) -> Option<PathBuf> {
    show.id.strip_prefix("local:").map(PathBuf::from)
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Comment {
    pub at: f64,
    pub text: String,
}
pub fn comments(path: &Path) -> Vec<Comment> {
    let file = path.with_extension("danmaku.json");
    if !file.is_file() || file.metadata().map_or(true, |m| m.len() > 4_000_000) {
        return vec![];
    }
    let mut out: Vec<Comment> = fs::read(file)
        .ok()
        .and_then(|v| serde_json::from_slice(&v).ok())
        .unwrap_or_default();
    out.retain(|x| x.at >= 0. && x.text.chars().count() <= 100 && !x.text.trim().is_empty());
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    out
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
    #[test]
    fn manifest_identity_and_comments() {
        let base = std::env::temp_dir().join(format!("yingke-list-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let file = base.join("S1E2.mp4");
        fs::write(&file, []).unwrap();
        fs::write(base.join("S1E10.mp4"), []).unwrap();
        assert_eq!(import(&base).unwrap().episodes[0].title, "S1E2");
        let m3u = base.join("测试.m3u");
        fs::write(&m3u,"#EXTM3U\n#PLAYLIST:测试\n#EXTINF:10,第 1 集\nS1E2.mp4\nhttps://example.org/t.mp4?secret=1").unwrap();
        let show = import(&m3u).unwrap();
        assert_eq!(show.total, 2);
        assert_eq!(show.episodes[0].title, "第 1 集");
        assert!(!show.episodes[1].id.contains("secret"));
        fs::write(&m3u, "#EXT-X-VERSION:7").unwrap();
        assert!(import(&m3u).is_err());
        fs::write(
            file.with_extension("danmaku.json"),
            r#"[{"at":3,"text":"晚"},{"at":-1,"text":"删"},{"at":2.2,"text":"早"}]"#,
        )
        .unwrap();
        assert_eq!(comments(&file).len(), 2);
        assert_eq!(comments(&file)[0].text, "早");
        fs::remove_dir_all(base).unwrap();
    }
}
