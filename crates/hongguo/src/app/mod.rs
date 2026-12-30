//! App source and device-aware transport.
//! SPDX-License-Identifier: GPL-3.0-only
mod catalogue;
mod comments;
mod device;
mod playback;

use device::{Device, DeviceStore};
use flate2::{Compression, write::GzEncoder};
use reqwest::{Client, Method, StatusCode, header};
use serde_json::Value;
use std::{collections::HashMap, io::Write, sync::Arc, time::Duration};
use tokio::sync::Mutex;
use yingke_core::{Episode, Media};

use crate::service::{CommentPage, DramaSource};
use crate::sign::{DeviceProfile, Process, SearchCursor, SignedRequest, now_ms};
use crate::{Chart, Error, Page, Query, Result, Stream, read_body};

#[derive(Clone, Default)]
struct CatalogCursor {
    offset: u64,
    session_id: String,
}

#[derive(Clone)]
pub struct AppSource {
    inner: Arc<Inner>,
}

struct Inner {
    devices: DeviceStore,
    process: Process,
    client: Client,
    rotation: Mutex<u64>,
    catalogs: Mutex<HashMap<(String, String, u32), CatalogCursor>>,
    searches: Mutex<HashMap<(String, u32), SearchCursor>>,
    stars: Mutex<HashMap<(String, u32), CatalogCursor>>,
}

impl AppSource {
    pub fn new(data_dir: std::path::PathBuf) -> Result<Self> {
        let client = Client::builder()
            .user_agent("Yingke/0.3 (Linux; app)")
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(crate::net)?;
        let process = Process::new();
        let devices = DeviceStore::new(data_dir, client.clone());
        Ok(Self {
            inner: Arc::new(Inner {
                devices,
                process,
                client,
                rotation: Mutex::new(0),
                catalogs: Mutex::new(HashMap::new()),
                searches: Mutex::new(HashMap::new()),
                stars: Mutex::new(HashMap::new()),
            }),
        })
    }

    async fn device(&self) -> Result<Device> {
        self.inner.devices.get().await
    }

    async fn rotate_device(&self, previous: &str) -> Result<Device> {
        const MIN_INTERVAL_MS: u64 = 30_000;
        let mut last = self.inner.rotation.lock().await;
        let current = self.device().await?;
        if current.device_id != previous {
            return Ok(current);
        }
        let now = now_ms();
        if now.saturating_sub(*last) < MIN_INTERVAL_MS {
            return Err(Error::Busy);
        }
        let device = self.inner.devices.rotate(previous).await?;
        *last = now_ms();
        Ok(device)
    }

    async fn profile(&self, version_code: &str, version_name: &str) -> Result<DeviceProfile> {
        let device = self.device().await?;
        Ok(DeviceProfile {
            device_id: device.device_id,
            iid: device.iid,
            cdid: device.cdid,
            version_code: version_code.to_owned(),
            version_name: version_name.to_owned(),
        })
    }

    async fn send(&self, request: SignedRequest, method: Method, max: usize) -> Result<Value> {
        let cookie = self.inner.devices.cookie_header(&request.url).await;
        let mut builder = self.inner.client.request(method, &request.url);
        for (key, value) in &request.headers {
            if key.eq_ignore_ascii_case("cookie") {
                continue;
            }
            builder = builder.header(key, value);
        }
        if !cookie.is_empty() {
            builder = builder.header(header::COOKIE, cookie);
        }
        if let Some(body) = request.body {
            builder = builder.body(body);
        }
        let response = builder.send().await.map_err(crate::net)?;
        let status = response.status();
        self.inner
            .devices
            .update_cookies(response.url(), response.headers())
            .await;
        if status != StatusCode::OK {
            return Err(match status.as_u16() {
                401 | 403 => Error::Authorization,
                404 => Error::Unavailable,
                410 => Error::Expired,
                429 => Error::Busy,
                code => Error::Status(code),
            });
        }
        let bytes = read_body(response, max).await?;
        if bytes.iter().all(u8::is_ascii_whitespace) {
            return Err(Error::Empty);
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Shape)?;
        if !value.is_object() {
            return Err(Error::Shape);
        }
        let code = value
            .get("code")
            .or_else(|| value.get("Code"))
            .or_else(|| value.get("status_code"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        if code != 0 {
            return Err(if code == 110001 {
                Error::Busy
            } else {
                Error::App(format!("App 接口返回业务错误（{code}）"))
            });
        }
        Ok(value)
    }
}

impl DramaSource for AppSource {
    async fn artwork(&self, src: &str) -> Result<Vec<u8>> {
        let url = reqwest::Url::parse(src).map_err(|_| Error::Url)?;
        let host = url.host_str().unwrap_or_default();
        let trusted = url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
            && ["byteimg.com", "fqnovelpic.com"]
                .iter()
                .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")));
        if !trusted {
            return Err(Error::Unsupported);
        }
        let response = self
            .inner
            .client
            .get(url)
            .send()
            .await
            .map_err(crate::net)?;
        if !response.status().is_success() {
            return Err(Error::Status(response.status().as_u16()));
        }
        let bytes = read_body(response, 8_000_000).await?;
        crate::image_bytes(bytes)
    }

    async fn page(&self, query: &Query) -> Result<Page> {
        match query {
            Query::Home => {
                let mut page = self.page_rank("hot-drama", 1).await?;
                page.banners = page.items.iter().take(4).cloned().collect();
                page.more = false;
                Ok(page)
            }
            Query::Rank(Chart::Hot, page) => self.page_rank("hot-drama", *page).await,
            Query::Rank(Chart::Real, page) => self.page_rank("hot-real-drama", *page).await,
            Query::Rank(Chart::Comic, page) => self.page_rank("hot-comic-drama", *page).await,
            Query::Rank(Chart::Ai, page) => self.page_rank("hot-ai-drama", *page).await,
            Query::Rank(..) => Err(Error::Unsupported),
            Query::Category(category, genre, page) => {
                let slug = match category {
                    crate::Category::Real => "real-drama",
                    crate::Category::Comic => "comic-drama",
                    crate::Category::Ai => "ai-drama",
                };
                self.page_catalog(slug, genre, *page).await
            }
            Query::Detail(id) => self.detail(id).await,
            Query::Actor(id, page) => self.page_actor(id, *page).await,
            Query::Stars(people, page) => self.page_stars(*people, *page).await,
            Query::Search(term, page) => self.page_search(term.trim(), *page).await,
        }
    }

    async fn stream(&self, series: &str, ep: &Episode, quality: u32) -> Result<Stream> {
        if !crate::valid_id(series) || !crate::valid_id(&ep.id) {
            return Err(Error::Url);
        }
        if !matches!(ep.source, Media::Catalogue { .. }) {
            return Err(Error::Unsupported);
        }
        self.resolve_stream(&ep.id, quality).await
    }

    async fn comments(&self, series: &str, episode: &str) -> Result<CommentPage> {
        self.comments_impl(series, episode).await
    }
}

fn gzip_json(body: &Value) -> Result<Vec<u8>> {
    let raw = serde_json::to_vec(body).map_err(|_| Error::Shape)?;
    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    gzip.write_all(&raw).map_err(|_| Error::Shape)?;
    gzip.finish().map_err(|_| Error::Shape)
}

fn text(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        text.trim().to_string()
    } else if let Some(n) = value.as_u64() {
        n.to_string()
    } else if let Some(n) = value.as_i64() {
        n.to_string()
    } else if let Some(n) = value.as_f64() {
        n.to_string()
    } else {
        String::new()
    }
}

fn nonempty(value: String) -> Option<String> {
    (!value.is_empty()).then_some(value)
}
