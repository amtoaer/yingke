//! One network thread. UI navigation cancels work and carries a monotonically increasing id.
mod cache;

use crate::playback::Prepared;
use cache::DiskCache;
use lru::LruCache;
use rune::{Image, ImageCache, ImageLimits, Waker};
use std::{
    collections::HashMap, num::NonZeroUsize, path::PathBuf, sync::Arc, thread, time::Duration,
};
use tokio::{sync::Semaphore, task::JoinSet};
use tokio_util::sync::CancellationToken;
use yingke_core::Episode;
#[cfg(feature = "test-fixture")]
use yingke_hongguo::Fixture as Service;
#[cfg(not(feature = "test-fixture"))]
use yingke_hongguo::Service;
use yingke_hongguo::{Chart, CommentPage, DramaSource, Error, Feed, Page, Query};

const DISK: u64 = 256 * 1024 * 1024;

type Reply = Result<Page, String>;
enum Request {
    Page(u64, Query, Option<Feed>, CancellationToken),
    Resolve(u64, String, Episode, u32, CancellationToken),
    Comments(u64, String, String, CancellationToken),
    Art(String, CancellationToken),
    Clean,
}
pub enum Update {
    Page(u64, Box<Reply>),
    Sibling(u64, Box<yingke_core::Show>),
    Stream(u64, CancellationToken, Result<Prepared, Error>),
    Comments(u64, CancellationToken, Result<CommentPage, Error>),
    Art(String, Option<Vec<u8>>),
    Cleared,
}
impl Update {
    pub fn page(id: u64, reply: Reply) -> Self {
        Self::Page(id, Box::new(reply))
    }
}
/// Public lists provide a bounded title/genre index when the search service
/// refuses a request. Never substitute unrelated results, or claim full coverage.
async fn catalogue_search(
    provider: &Service,
    cache: &DiskCache,
    term: &str,
    online: bool,
    reason: &str,
) -> Reply {
    let mut collected = Page {
        source: Feed::Cached,
        ..Page::default()
    };
    let mut found = std::collections::HashSet::new();
    let mut sources = 0;
    for query in [
        Query::Home,
        Query::Rank(Chart::Hot, 1),
        Query::Rank(Chart::New, 1),
        Query::Rank(Chart::Prestige, 1),
    ] {
        let list = if let Some(data) = cache.page(&query).await {
            data
        } else if online {
            match provider.page(&query).await {
                Ok(page) => {
                    cache.save_page(&query, &page).await;
                    page
                }
                Err(_) => continue,
            }
        } else {
            continue;
        };
        sources += 1;
        collected.items.extend(
            list.items
                .into_iter()
                .chain(list.banners)
                .filter(|x| x.matches(term) && found.insert(x.id.clone())),
        );
    }
    if sources == 0 {
        return Err(reason.to_string());
    }
    collected.note = format!("{reason}。仅在 {sources} 个公开列表和已浏览剧目中匹配。");
    Ok(collected)
}
async fn fetch(provider: &Service, q: Query, source: Option<Feed>, cache: &DiskCache) -> Reply {
    let result = match source {
        Some(source) => provider.next_page(&q, source).await,
        None => provider.page(&q).await,
    };
    match result {
        Ok(p) => {
            cache.save_page(&q, &p).await;
            Ok(p)
        }
        Err(Error::App(_) | Error::Empty) if matches!(q, Query::Detail(_)) => {
            Err("暂时无法加载分集，请稍后重试".into())
        }
        Err(
            e @ (Error::Authorization
            | Error::Protected
            | Error::Busy
            | Error::Status(401 | 403 | 429)),
        ) => Err(e.to_string()),
        Err(e) => {
            if let Query::Search(term, 1) = &q {
                let web = matches!(e, Error::Status(444));
                let reason = if web {
                    "全站搜索请求被拒绝（HTTP 444）".into()
                } else {
                    e.to_string()
                };
                return catalogue_search(provider, cache, term, web, &reason).await;
            }
            let mut page = cache.page(&q).await.ok_or_else(|| e.to_string())?;
            page.note = if matches!(q, Query::Detail(_)) {
                "当前显示缓存，联网后刷新可获取分集"
            } else {
                "当前显示缓存，联网后可刷新"
            }
            .into();
            page.source = Feed::Cached;
            Ok(page)
        }
    }
}
async fn art(provider: &Service, url: &str, cache: &DiskCache) -> Option<Vec<u8>> {
    if let Some(data) = cache.cover(url).await {
        return Some(data);
    }
    let data = provider.artwork(url).await.ok()?;
    cache.save_cover(url, data).await
}

async fn cancellable<T>(
    token: &CancellationToken,
    operation: impl Future<Output = T>,
) -> Option<T> {
    tokio::select! {
        biased;
        _ = token.cancelled() => None,
        value = operation => Some(value),
    }
}

struct NetworkWorker {
    provider: Option<Service>,
    disk: DiskCache,
    slots: Semaphore,
    results: flume::Sender<Update>,
    wake: Waker,
}

impl NetworkWorker {
    async fn run(self, requests: flume::Receiver<Request>) {
        self.disk.prune(DISK).await;
        let worker = Arc::new(self);
        let mut tasks = JoinSet::new();
        let mut count = 0u64;
        loop {
            let request = tokio::select! {
                Some(_) = tasks.join_next() => continue,
                request = requests.recv_async() => request,
            };
            let Ok(request) = request else { break };
            if matches!(request, Request::Clean) {
                worker.disk.prune(0).await;
                worker.publish(Update::Cleared);
                continue;
            }
            count += 1;
            let worker = worker.clone();
            tasks.spawn(async move {
                if let Some(event) = worker.handle(request).await {
                    worker.publish(event);
                    if count.is_multiple_of(16) {
                        worker.disk.prune(DISK - 16 * 1024 * 1024).await;
                    }
                }
            });
        }
    }

    fn publish(&self, event: Update) -> bool {
        if self.results.send(event).is_err() {
            return false;
        }
        (self.wake)();
        true
    }

    async fn handle(&self, request: Request) -> Option<Update> {
        let provider = self.provider.as_ref();
        let disk = &self.disk;
        match request {
            Request::Page(id, query, source, token) => {
                let Some(provider) = provider else {
                    return Some(Update::page(id, Err("无法初始化红果服务".into())));
                };
                let details = matches!(query, Query::Detail(_));
                let page = cancellable(&token, fetch(provider, query, source, disk)).await?;
                if details
                    && let Ok(view) = &page
                    && let Some(other) = yingke_hongguo::candidate(view)
                {
                    let follow = Query::Detail(other.id.clone());
                    if !self.publish(Update::page(id, page)) {
                        return None;
                    }
                    let other = cancellable(&token, fetch(provider, follow, None, disk)).await?;
                    let related = other.ok()?.items.into_iter().next()?;
                    return Some(Update::Sibling(id, Box::new(related)));
                }
                Some(Update::page(id, page))
            }
            Request::Resolve(id, series, ep, quality, token) => {
                let result = cancellable(&token, async {
                    let provider = provider.ok_or(Error::Network)?;
                    let stream = provider.stream(&series, &ep, quality).await?;
                    Prepared::prepare(stream, &token).await
                })
                .await?;
                Some(Update::Stream(id, token, result))
            }
            Request::Comments(id, series, episode, token) => {
                let result = cancellable(&token, provider?.comments(&series, &episode)).await?;
                Some(Update::Comments(id, token, result))
            }
            Request::Art(url, token) => {
                let bytes = cancellable(&token, async {
                    let _permit = self.slots.acquire().await.ok()?;
                    art(provider?, &url, disk).await
                })
                .await?;
                Some(Update::Art(url, bytes))
            }
            Request::Clean => None,
        }
    }
}

pub struct Network {
    tx: flume::Sender<Request>,
    pub rx: flume::Receiver<Update>,
    cancel: CancellationToken,
    fetching: HashMap<String, CancellationToken>,
    pub cache: ImageCache,
    pub images: LruCache<String, Image>,
}
impl Network {
    pub fn start(
        wake: Waker,
        mpris: crate::mpris::Service,
        dir: PathBuf,
        app_data: PathBuf,
    ) -> Self {
        let (tx, requests) = flume::unbounded();
        let (results, rx) = flume::unbounded();
        let cache = ImageCache::new(wake.clone());
        let _ = thread::Builder::new()
            .name("yingke-network".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                rt.block_on(async move {
                    let worker = NetworkWorker {
                        provider: Service::new(app_data).ok(),
                        disk: DiskCache::new(dir),
                        slots: Semaphore::new(2),
                        results,
                        wake,
                    };
                    tokio::join!(worker.run(requests), mpris.run());
                });
                rt.shutdown_timeout(Duration::from_millis(250));
            });
        Self {
            tx,
            rx,
            cancel: CancellationToken::new(),
            fetching: HashMap::new(),
            cache,
            images: LruCache::new(NonZeroUsize::new(60).unwrap()),
        }
    }
    pub fn cancel(&mut self) {
        self.cancel.cancel();
        self.cancel = CancellationToken::new();
        self.fetching.clear();
    }
    pub fn page(&mut self, id: u64, q: Query, source: Option<Feed>) {
        let _ = self
            .tx
            .send(Request::Page(id, q, source, self.cancel.child_token()));
    }
    pub fn resolve(
        &self,
        id: u64,
        series: String,
        ep: Episode,
        quality: u32,
    ) -> Option<CancellationToken> {
        let token = self.cancel.child_token();
        self.tx
            .send(Request::Resolve(id, series, ep, quality, token.clone()))
            .ok()?;
        Some(token)
    }
    pub fn comments(&self, id: u64, series: String, episode: String) -> Option<CancellationToken> {
        let token = self.cancel.child_token();
        self.tx
            .send(Request::Comments(id, series, episode, token.clone()))
            .ok()?;
        Some(token)
    }
    pub fn clear(&mut self) {
        self.images.clear();
        let _ = self.tx.send(Request::Clean);
    }
    pub fn image(&mut self, url: &str, visible: bool) {
        if !visible {
            if let Some(token) = self.fetching.remove(url) {
                token.cancel()
            }
        } else if !url.is_empty() && !self.images.contains(url) && !self.fetching.contains_key(url)
        {
            let token = self.cancel.child_token();
            self.fetching.insert(url.into(), token.clone());
            let _ = self.tx.send(Request::Art(url.into(), token));
        } else {
            self.images.promote(url);
        }
    }
    pub fn received(&mut self, url: String, bytes: Option<Vec<u8>>, wide: bool) {
        self.fetching.remove(&url);
        if let Some(bytes) = bytes {
            let limits = ImageLimits::new()
                .with_max_source_side(6144)
                .with_max_source_pixels(16_000_000)
                .with_max_source_alloc(72 * 1024 * 1024)
                .with_first_frame_only(true)
                .with_mips(false);
            let img = self.cache.load_scaled_with_limits(
                bytes,
                if wide { 1200. } else { 360. },
                1.,
                limits,
            );
            self.images.put(url, img);
            self.trim();
        }
    }
    pub fn trim(&mut self) {
        let mut bytes: usize = self
            .images
            .iter()
            .map(|(_, image)| image.decoded_bytes())
            .sum();
        while bytes > 64 * 1024 * 1024 && self.images.len() > 1 {
            if let Some((_, img)) = self.images.pop_lru() {
                bytes = bytes.saturating_sub(img.decoded_bytes())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancelled_request_cannot_deliver_a_ready_result() {
        let token = CancellationToken::new();
        let child = token.child_token();
        token.cancel();
        assert_eq!(cancellable(&child, std::future::ready(42)).await, None);
    }
}
