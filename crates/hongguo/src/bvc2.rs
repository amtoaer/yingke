//! ByteVC2 fallback: transcode with a patched FFmpeg sidecar.
//! SPDX-License-Identifier: GPL-3.0-only
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use std::sync::OnceLock;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

use crate::{Codec, Error, Result, Stream};

const MAX_INPUT: usize = 1024 * 1024 * 1024;
static EMBEDDED: OnceLock<PathBuf> = OnceLock::new();

pub fn set_binary_path(path: PathBuf) {
    let _ = EMBEDDED.set(path);
}

pub fn binary_path() -> Option<PathBuf> {
    if let Some(path) = EMBEDDED.get()
        && path.is_file()
    {
        return Some(path.clone());
    }
    if let Some(path) = std::env::var_os("YINGKE_BVC2_FFMPEG") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(path) = exe.parent().map(|p| p.join("yingke-bvc2-ffmpeg"))
        && path.is_file()
    {
        return Some(path);
    }
    let arch = std::env::consts::ARCH;
    let candidates = [
        format!("x64"),
        format!("x86_64"),
        arch.to_string(),
        "arm64".to_string(),
        "aarch64".to_string(),
    ];
    for arch in candidates {
        for name in ["yingke-bvc2-ffmpeg", "ffmpeg"] {
            let path = Path::new("build").join("bytevc2").join(&arch).join(name);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

fn limit_bytes(seconds: f64) -> u64 {
    let base = 128 * 1024 * 1024u64;
    if !seconds.is_finite() || seconds <= 0.0 {
        return base;
    }
    let scaled = (seconds * 2.2 * 1024.0 * 1024.0).ceil() as u64;
    scaled.clamp(base, 1024 * 1024 * 1024)
}

pub async fn prepare(mut stream: Stream, cancel: CancellationToken) -> Result<Stream> {
    if stream.codec != Codec::ByteVc2 {
        return Ok(stream);
    }
    let binary = binary_path()
        .ok_or_else(|| Error::App("未找到 ByteVC2 转码器，请安装 yingke-bvc2-ffmpeg".into()))?;
    let suffix = crate::sign::hex_lower(&crate::sign::random_bytes::<8>());
    let dir = std::env::temp_dir().join(format!("yingke-bvc2-{}-{suffix}", std::process::id()));
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .map_err(|_| Error::App("无法创建 ByteVC2 临时目录".into()))?;
    }
    let input = dir.join("input.mp4");
    let output = dir.join("output.mp4");
    let cleanup = || {
        let _ = std::fs::remove_dir_all(&dir);
    };
    let result = prepare_inner(&binary, &input, &output, &stream, &cancel, &cleanup).await;
    match result {
        Ok(proxy) => {
            let url = proxy.url().to_string();
            stream.url = url;
            stream.key = None;
            stream.codec = Codec::H264;
            stream.user_agent = String::new();
            stream.plan = None;
            stream.proxy = Some(proxy);
            Ok(stream)
        }
        Err(error) => {
            cleanup();
            Err(error)
        }
    }
}

async fn prepare_inner(
    binary: &Path,
    input: &Path,
    output: &Path,
    stream: &Stream,
    cancel: &CancellationToken,
    cleanup: &impl Fn(),
) -> Result<crate::MediaProxy> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(crate::net)?;
    let response = client
        .get(&stream.url)
        .header(reqwest::header::USER_AGENT, &stream.user_agent)
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .send()
        .await
        .map_err(crate::net)?;
    if !response.status().is_success() {
        cleanup();
        return Err(Error::Status(response.status().as_u16()));
    }
    let mut file = tokio::fs::File::create(input)
        .await
        .map_err(|_| Error::App("无法创建 ByteVC2 输入文件".into()))?;
    let mut response = response;
    let mut total = 0usize;
    loop {
        let chunk = tokio::select! {
            _ = cancel.cancelled() => { cleanup(); return Err(Error::Network); }
            chunk = response.chunk() => chunk.map_err(crate::net)?,
        };
        let Some(chunk) = chunk else { break };
        total += chunk.len();
        if total > MAX_INPUT {
            cleanup();
            return Err(Error::Limit);
        }
        file.write_all(&chunk)
            .await
            .map_err(|_| Error::App("无法写入 ByteVC2 输入文件".into()))?;
    }
    file.flush().await.ok();
    drop(file);

    let mut command = tokio::process::Command::new(binary);
    command.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
    if let Some(key) = stream.key {
        command.args(["-decryption_key", &crate::sign::hex_lower(&key)]);
    }
    command
        .arg("-i")
        .arg(input)
        .args([
            "-map",
            "0:v:0",
            "-map",
            "0:a:0?",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "25",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-movflags",
            "+faststart",
            "-y",
        ])
        .arg(output)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = command.spawn().map_err(|_| {
        cleanup();
        Error::App("ByteVC2 转码器不可用，请检查 yingke-bvc2-ffmpeg".into())
    })?;
    let status = tokio::select! {
        _ = cancel.cancelled() => {
            let _ = child.kill().await;
            cleanup();
            return Err(Error::Network);
        }
        result = tokio::time::timeout(Duration::from_secs(300), child.wait()) => {
            match result {
                Ok(Ok(status)) => status,
                _ => {
                    let _ = child.kill().await;
                    cleanup();
                    return Err(Error::App("ByteVC2 转码超时或失败".into()));
                }
            }
        }
    };
    if !status.success() {
        cleanup();
        return Err(Error::App("ByteVC2 视频转换失败".into()));
    }
    let size = std::fs::metadata(output)
        .map_err(|_| Error::App("ByteVC2 输出文件缺失".into()))?
        .len();
    if size == 0 || size >= limit_bytes(stream.seconds) {
        cleanup();
        return Err(Error::Limit);
    }
    crate::MediaProxy::start_file(output.to_path_buf(), directory(output)).map_err(|e| {
        cleanup();
        e
    })
}

fn directory(path: &Path) -> PathBuf {
    path.parent().unwrap_or(path).to_path_buf()
}
