//! ByteVC2 fallback: transcode with a patched FFmpeg sidecar.
//! SPDX-License-Identifier: GPL-3.0-only
use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

use crate::{Codec, Error, Result, Stream};

const MAX_INPUT: usize = 1024 * 1024 * 1024;

fn executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

fn binary_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("YINGKE_BVC2_FFMPEG").map(PathBuf::from)
        && executable(&path)
    {
        return Some(path);
    }
    let path = std::env::current_exe()
        .ok()?
        .with_file_name("yingke-bvc2-ffmpeg");
    executable(&path).then_some(path)
}

pub(super) async fn transcoder() -> Option<PathBuf> {
    tokio::task::spawn_blocking(binary_path)
        .await
        .ok()
        .flatten()
}

pub(super) fn missing_transcoder() -> Error {
    Error::App("未找到 ByteVC2 转码器，请安装 yingke-bvc2-ffmpeg".into())
}

fn limit_bytes(seconds: f64) -> u64 {
    let base = 128 * 1024 * 1024u64;
    if !seconds.is_finite() || seconds <= 0.0 {
        return base;
    }
    let scaled = (seconds * 2.2 * 1024.0 * 1024.0).ceil() as u64;
    scaled.clamp(base, 1024 * 1024 * 1024)
}

struct PendingDirectory(Option<PathBuf>);

impl Drop for PendingDirectory {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

pub async fn prepare(mut stream: Stream, cancel: CancellationToken) -> Result<Stream> {
    if stream.codec != Codec::ByteVc2 {
        return Ok(stream);
    }
    let binary = transcoder().await.ok_or_else(missing_transcoder)?;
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
    let mut pending = PendingDirectory(Some(dir));
    let proxy = prepare_inner(&binary, &input, &output, &stream, &cancel).await?;
    pending.0 = None;
    stream.url = proxy.url().to_string();
    stream.key = None;
    stream.codec = Codec::H264;
    stream.user_agent = String::new();
    stream.plan = None;
    stream.proxy = Some(proxy);
    Ok(stream)
}

async fn prepare_inner(
    binary: &Path,
    input: &Path,
    output: &Path,
    stream: &Stream,
    cancel: &CancellationToken,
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
        return Err(Error::Status(response.status().as_u16()));
    }
    let mut file = tokio::fs::File::create(input)
        .await
        .map_err(|_| Error::App("无法创建 ByteVC2 输入文件".into()))?;
    let mut response = response;
    let mut total = 0usize;
    loop {
        let chunk = tokio::select! {
            _ = cancel.cancelled() => return Err(Error::Network),
            chunk = response.chunk() => chunk.map_err(crate::net)?,
        };
        let Some(chunk) = chunk else { break };
        total += chunk.len();
        if total > MAX_INPUT {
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
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = command
        .spawn()
        .map_err(|_| Error::App("ByteVC2 转码器不可用，请检查 yingke-bvc2-ffmpeg".into()))?;
    let status = tokio::select! {
        _ = cancel.cancelled() => {
            let _ = child.kill().await;
            return Err(Error::Network);
        }
        result = tokio::time::timeout(Duration::from_secs(300), child.wait()) => {
            match result {
                Ok(Ok(status)) => status,
                _ => {
                    let _ = child.kill().await;
                    return Err(Error::App("ByteVC2 转码超时或失败".into()));
                }
            }
        }
    };
    if !status.success() {
        return Err(Error::App("ByteVC2 视频转换失败".into()));
    }
    let size = std::fs::metadata(output)
        .map_err(|_| Error::App("ByteVC2 输出文件缺失".into()))?
        .len();
    if size == 0 || size >= limit_bytes(stream.seconds) {
        return Err(Error::Limit);
    }
    crate::MediaProxy::start_file(output.to_path_buf(), directory(output))
}

fn directory(path: &Path) -> PathBuf {
    path.parent().unwrap_or(path).to_path_buf()
}
