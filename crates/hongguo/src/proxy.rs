//! Loopback HTTP media proxy for CENC streams. One proxy = one playback session.
//! SPDX-License-Identifier: GPL-3.0-only
use std::{fs as std_fs, net::TcpListener, path::PathBuf, sync::Arc, thread, time::Duration};

use reqwest::{Client, header};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_util::sync::CancellationToken;

use crate::cenc::CencPlan;
use crate::{Error, Result, Stream};

const CHUNK: u64 = 512 * 1024;

#[derive(Clone)]
struct CencState {
    plan: Arc<CencPlan>,
    key: [u8; 16],
    url: String,
    user_agent: String,
    client: Client,
}

#[derive(Clone)]
struct State {
    token: String,
    cenc: Option<CencState>,
    file: Option<PathBuf>,
}

impl State {
    fn size(&self) -> Result<u64> {
        if let Some(cenc) = &self.cenc {
            Ok(cenc.plan.size)
        } else if let Some(file) = &self.file {
            Ok(std_fs::metadata(file).map_err(|_| Error::Network)?.len())
        } else {
            Err(Error::Shape)
        }
    }
}

pub struct MediaProxy {
    url: String,
    cancel: CancellationToken,
    cleanup: Option<PathBuf>,
}

impl MediaProxy {
    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn start(stream: Stream) -> Result<Self> {
        let key = stream.key.ok_or(Error::Protected)?;
        let plan = stream.plan.clone().ok_or(Error::Protected)?;
        let token = crate::sign::hex_lower(&crate::sign::random_bytes::<16>());
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| Error::Network)?;
        listener.set_nonblocking(true).map_err(|_| Error::Network)?;
        let addr = listener.local_addr().map_err(|_| Error::Network)?;
        let url = format!("http://127.0.0.1:{}/{token}", addr.port());
        let state = State {
            token,
            cenc: Some(CencState {
                plan,
                key,
                url: stream.url,
                user_agent: stream.user_agent,
                client: Client::builder()
                    .connect_timeout(Duration::from_secs(5))
                    .timeout(Duration::from_secs(30))
                    .redirect(reqwest::redirect::Policy::none())
                    .build()
                    .map_err(crate::net)?,
            }),
            file: None,
        };
        Self::launch(listener, url, state, None)
    }

    pub fn start_file(path: PathBuf, cleanup: PathBuf) -> Result<Self> {
        let token = crate::sign::hex_lower(&crate::sign::random_bytes::<16>());
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| Error::Network)?;
        listener.set_nonblocking(true).map_err(|_| Error::Network)?;
        let addr = listener.local_addr().map_err(|_| Error::Network)?;
        let url = format!("http://127.0.0.1:{}/{token}", addr.port());
        let state = State {
            token,
            cenc: None,
            file: Some(path),
        };
        Self::launch(listener, url, state, Some(cleanup))
    }

    fn launch(
        listener: TcpListener,
        url: String,
        state: State,
        cleanup: Option<PathBuf>,
    ) -> Result<Self> {
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        thread::Builder::new()
            .name("yingke-media".into())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                runtime.block_on(async move {
                    let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
                        return;
                    };
                    loop {
                        tokio::select! {
                            _ = stop.cancelled() => break,
                            accepted = listener.accept() => {
                                let Ok((socket, _)) = accepted else { continue };
                                let state = state.clone();
                                let stop = stop.clone();
                                tokio::spawn(async move {
                                    let _ = handle(socket, state, stop).await;
                                });
                            }
                        }
                    }
                });
            })
            .map_err(|_| Error::Network)?;
        Ok(Self {
            url,
            cancel,
            cleanup,
        })
    }
}

impl Drop for MediaProxy {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(path) = &self.cleanup {
            if path.is_dir() {
                let _ = std_fs::remove_dir_all(path);
            } else {
                let _ = std_fs::remove_file(path);
            }
        }
    }
}

struct Request {
    method: String,
    path: String,
    range: Option<String>,
}

async fn read_request(socket: &mut TcpStream) -> Option<Request> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..n]);
        if buffer.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        if buffer.len() > 16 * 1024 {
            return None;
        }
    }
    let text = String::from_utf8_lossy(&buffer);
    let mut lines = text.split("\r\n");
    let first = lines.next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut range = None;
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((key, value)) = line.split_once(':')
            && key.trim().eq_ignore_ascii_case("range")
        {
            range = Some(value.trim().to_string());
        }
    }
    Some(Request {
        method,
        path,
        range,
    })
}

fn parse_range(value: &str, size: u64) -> Option<(u64, u64)> {
    let value = value.trim().strip_prefix("bytes=")?;
    if value.contains(',') {
        return None;
    }
    let (start, end) = value.split_once('-')?;
    if start.is_empty() {
        let suffix: u64 = end.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = size.saturating_sub(suffix);
        return Some((start, size - 1));
    }
    let start: u64 = start.parse().ok()?;
    if start >= size {
        return None;
    }
    let end = if end.is_empty() {
        size - 1
    } else {
        end.parse::<u64>().ok()?.min(size - 1)
    };
    if start > end {
        return None;
    }
    Some((start, end))
}

async fn handle(mut socket: TcpStream, state: State, stop: CancellationToken) -> Result<()> {
    let Some(request) = read_request(&mut socket).await else {
        return Ok(());
    };
    if request.method != "GET" && request.method != "HEAD" {
        let _ = socket
            .write_all(b"HTTP/1.1 405 Method Not Allowed\r\nConnection: close\r\n\r\n")
            .await;
        return Ok(());
    }
    let path = request
        .path
        .split('?')
        .next()
        .unwrap_or("")
        .trim_start_matches('/');
    if path != state.token {
        let _ = socket
            .write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n")
            .await;
        return Ok(());
    }
    let size = state.size()?;
    let (start, end, partial) = if let Some(range) = &request.range {
        match parse_range(range, size) {
            Some((start, end)) => (start, end, true),
            None => {
                let _ = socket
                    .write_all(
                        format!(
                            "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{size}\r\nConnection: close\r\n\r\n"
                        )
                        .as_bytes(),
                    )
                    .await;
                return Ok(());
            }
        }
    } else {
        (0, size.saturating_sub(1), false)
    };
    let length = end - start + 1;
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: video/mp4\r\nAccept-Ranges: bytes\r\nContent-Length: {length}\r\nCache-Control: no-store\r\nConnection: close\r\n",
        if partial { 206 } else { 200 },
        if partial { "Partial Content" } else { "OK" }
    );
    if partial {
        head.push_str(&format!("Content-Range: bytes {start}-{end}/{size}\r\n"));
    }
    head.push_str("\r\n");
    socket
        .write_all(head.as_bytes())
        .await
        .map_err(|_| Error::Network)?;
    if request.method == "HEAD" {
        return Ok(());
    }
    if let Some(file) = &state.file {
        return serve_file(file, start, end, &mut socket, &stop).await;
    }
    serve_range(&state, start, end, &mut socket, &stop).await
}

async fn serve_range(
    state: &State,
    start: u64,
    end: u64,
    socket: &mut TcpStream,
    stop: &CancellationToken,
) -> Result<()> {
    let cenc = state.cenc.as_ref().ok_or(Error::Shape)?;
    for segment in &cenc.plan.segments {
        let seg_end = segment.start + segment.size - 1;
        if end < segment.start || start > seg_end {
            continue;
        }
        let from = start.max(segment.start);
        let to = end.min(seg_end);
        if let Some(buffer) = &segment.buffer {
            let a = (from - segment.start) as usize;
            let b = (to - segment.start + 1) as usize;
            socket
                .write_all(&buffer[a..b])
                .await
                .map_err(|_| Error::Network)?;
            continue;
        }
        let remote = segment.remote.ok_or(Error::Shape)?;
        let mut position = from;
        while position <= to {
            if stop.is_cancelled() {
                return Err(Error::Network);
            }
            let length = CHUNK.min(to - position + 1);
            let remote_start = remote + (position - segment.start);
            let remote_end = remote_start + length - 1;
            let mut data = fetch_remote(cenc, remote_start, remote_end).await?;
            let chunk_end = remote_start + data.len() as u64;
            for sample in &cenc.plan.samples {
                let sample_end = sample.offset + sample.size;
                if sample_end <= remote_start {
                    continue;
                }
                if sample.offset >= chunk_end {
                    break;
                }
                let begin = remote_start.max(sample.offset);
                let finish = chunk_end.min(sample_end);
                if begin >= finish {
                    continue;
                }
                let within = begin - sample.offset;
                let slice = (begin - remote_start) as usize..(finish - remote_start) as usize;
                let plain = crate::cenc::decrypt_sample_range(
                    &cenc.key,
                    &sample.iv,
                    within,
                    &data[slice.clone()],
                );
                data[slice].copy_from_slice(&plain);
            }
            socket.write_all(&data).await.map_err(|_| Error::Network)?;
            position += length;
        }
    }
    Ok(())
}

async fn serve_file(
    path: &PathBuf,
    start: u64,
    end: u64,
    socket: &mut TcpStream,
    stop: &CancellationToken,
) -> Result<()> {
    use std::os::unix::fs::FileExt;
    let file = std_fs::File::open(path).map_err(|_| Error::Network)?;
    let mut position = start;
    while position <= end {
        if stop.is_cancelled() {
            return Err(Error::Network);
        }
        let length = CHUNK.min(end - position + 1) as usize;
        let mut buffer = vec![0u8; length];
        let mut read = 0usize;
        while read < length {
            let n = file
                .read_at(&mut buffer[read..], position + read as u64)
                .map_err(|_| Error::Network)?;
            if n == 0 {
                return Err(Error::Shape);
            }
            read += n;
        }
        socket
            .write_all(&buffer)
            .await
            .map_err(|_| Error::Network)?;
        position += length as u64;
    }
    Ok(())
}

async fn fetch_remote(cenc: &CencState, start: u64, end: u64) -> Result<Vec<u8>> {
    let response =
        crate::media::get_range(&cenc.client, &cenc.url, &cenc.user_agent, start, end).await?;
    let status = response.status().as_u16();
    if status != 206 && status != 200 {
        return Err(Error::Status(status));
    }
    if status == 206 {
        let expected = format!("bytes {start}-{end}/");
        let value = response
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !value.starts_with(&expected) {
            return Err(Error::Shape);
        }
    }
    let expected = (end - start + 1) as usize;
    let mut response = response;
    let mut out = Vec::with_capacity(expected);
    while let Some(chunk) = response.chunk().await.map_err(crate::net)? {
        if out.len() + chunk.len() > expected {
            return Err(Error::Limit);
        }
        out.extend_from_slice(&chunk);
    }
    if status == 206 && out.len() != expected {
        return Err(Error::Shape);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn file_proxy_serves_ranges_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!(
            "yingke-proxy-test-{}-{}",
            std::process::id(),
            crate::sign::now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("media.mp4");
        let data: Vec<u8> = (0..1024).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &data).unwrap();
        let proxy = MediaProxy::start_file(path, dir.clone()).unwrap();
        let response = reqwest::Client::new()
            .get(proxy.url())
            .header(header::RANGE, "bytes=100-199")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status().as_u16(), 206);
        let body = response.bytes().await.unwrap();
        assert_eq!(&body[..], &data[100..200]);
        drop(proxy);
        assert!(!dir.exists());
    }

    #[tokio::test]
    async fn cenc_proxy_serves_decrypted_mp4() {
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        const ENC: &str = "0000000866747970000000886d6f6f76000000807472616b000000786d646961000000706d696e66000000687374626c000000187374737a00000000000000000000000100000040000000147374636f0000000000000001000000980000001c7374736300000000000000010000000100000001000000010000001873656e6300000000000000011011121314151617000000486d6461748de7dac3d95eca9fd74f30c1ecf8247a8f25d1b3fd2d11a8a7b458d16a085434381abad4fc22edcfdb743e5361fad8b5d0799d5c9db89392e0fadda310eefde7";
        let encrypted = crate::sign::hex_decode(ENC).unwrap();
        let key: [u8; 16] = crate::sign::hex_decode("000102030405060708090a0b0c0d0e0f")
            .unwrap()
            .try_into()
            .unwrap();
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let shared = Arc::new(encrypted.clone());
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let data = Arc::clone(&shared);
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 1024];
                    loop {
                        let Ok(n) = socket.read(&mut chunk).await else {
                            return;
                        };
                        if n == 0 {
                            return;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    let text = String::from_utf8_lossy(&buf);
                    let range = text.lines().find_map(|line| {
                        let (k, v) = line.split_once(':')?;
                        k.trim()
                            .eq_ignore_ascii_case("range")
                            .then(|| v.trim().to_string())
                    });
                    let total = data.len() as u64;
                    let (start, end, partial) = if let Some(range) = range {
                        let value = range.strip_prefix("bytes=").unwrap();
                        let (a, b) = value.split_once('-').unwrap();
                        let start: u64 = a.parse().unwrap();
                        let end: u64 = if b.is_empty() {
                            total - 1
                        } else {
                            b.parse::<u64>().unwrap().min(total - 1)
                        };
                        (start, end, true)
                    } else {
                        (0, total - 1, false)
                    };
                    let body = &data[start as usize..=end as usize];
                    let mut response = format!(
                        "HTTP/1.1 {} {}\r\nContent-Type: video/mp4\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n",
                        if partial { 206 } else { 200 },
                        if partial { "Partial Content" } else { "OK" },
                        body.len()
                    );
                    if partial {
                        response
                            .push_str(&format!("Content-Range: bytes {start}-{end}/{total}\r\n"));
                    }
                    response.push_str("\r\n");
                    let _ = socket.write_all(response.as_bytes()).await;
                    let _ = socket.write_all(body).await;
                });
            }
        });
        let url = format!("http://{addr}/video.mp4");
        let client = Client::new();
        let plan = crate::cenc::probe(&client, &url, "test").await.unwrap();
        let stream = Stream {
            url,
            width: 0,
            height: 0,
            seconds: 0.0,
            expires_at: None,
            quality: 0,
            bytevc2_downgrade_from: None,
            refreshed: false,
            key: Some(key),
            codec: crate::Codec::H264,
            user_agent: "test".into(),
            plan: Some(Arc::new(plan)),
            proxy: None,
        };
        let proxy = MediaProxy::start(stream).unwrap();
        let body = reqwest::Client::new()
            .get(proxy.url())
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap();
        let expected = crate::cenc::decrypt_mp4_buffer(&encrypted, &key).unwrap();
        assert_eq!(&body[..], &expected[..]);
    }
}
