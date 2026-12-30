//! One network thread. UI navigation cancels work and carries a monotonically increasing id.
use crate::sources::{Service, Source, connect};
use lru::LruCache;
use rune::{Image, ImageCache, ImageLimits, Waker};
use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    fs,
    hash::{Hash, Hasher},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::Duration,
};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use yingke_core::Episode;
use yingke_hongguo::{Chart, CommentPage, DramaSource, Feed, Page, Query};

const DISK: u64 = 256 * 1024 * 1024;
fn key(v: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}
fn file(dir: &Path, name: u64) -> PathBuf {
    dir.join(format!("{name:016x}.cache"))
}
fn read(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let info = fs::metadata(path).ok()?;
    if !info.is_file() || info.len() > limit {
        return None;
    }
    let data = fs::read(path).ok()?;
    // Touch only our own cache entries; this timestamp drives LRU eviction.
    let _ = fs::File::options()
        .write(true)
        .open(path)
        .and_then(|f| f.set_modified(std::time::SystemTime::now()));
    Some(data)
}
fn prune(dir: &Path, budget: u64) {
    let Ok(list) = fs::read_dir(dir) else { return };
    let mut files = vec![];
    let mut total = 0;
    for entry in list.flatten() {
        if entry.path().extension().is_none_or(|v| v != "cache") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        total += meta.len();
        files.push((meta.modified().ok(), meta.len(), entry.path()));
    }
    files.sort_unstable();
    for (_, n, p) in files {
        if total <= budget {
            break;
        }
        if fs::remove_file(p).is_ok() {
            total -= n
        }
    }
}
fn put(dir: &Path, path: &Path, bytes: &[u8]) {
    let tmp = path.with_extension(format!("{}.part", std::process::id()));
    if fs::create_dir_all(dir).is_ok() && fs::write(&tmp, bytes).is_ok() {
        let _ = fs::rename(tmp, path);
    }
}
fn clean(page: &Page) -> Page {
    let mut p = page.clone();
    fn strip(s: &mut String) {
        if let Some(i) = s.find(['?', '#']) {
            s.truncate(i)
        }
    }
    for s in p
        .items
        .iter_mut()
        .chain(&mut p.banners)
        .chain(&mut p.related)
    {
        strip(&mut s.cover);
        strip(&mut s.wide);
        s.episodes.clear();
        for who in &mut s.people {
            strip(&mut who.avatar)
        }
    }
    for who in &mut p.actors {
        strip(&mut who.avatar)
    }
    if let Some(who) = &mut p.actor {
        strip(&mut who.avatar)
    }
    p
}
type Reply = Result<Page, String>;
enum Request {
    Page(u64, Query, CancellationToken),
    Resolve(u64, String, Episode, u32, CancellationToken),
    Comments(u64, String, String, CancellationToken),
    Art(String, CancellationToken),
    Clean,
}
pub enum Update {
    Page(u64, Box<Reply>),
    Sibling(u64, Box<yingke_core::Show>),
    Stream(
        u64,
        CancellationToken,
        Result<yingke_hongguo::Stream, yingke_hongguo::Error>,
    ),
    Comments(
        u64,
        CancellationToken,
        Result<CommentPage, yingke_hongguo::Error>,
    ),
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
    dir: &Path,
    term: &str,
    online: bool,
    reason: &str,
) -> Reply {
    let mut collected = Page::default();
    let mut found = std::collections::HashSet::new();
    let mut sources = 0;
    for query in [
        Query::Home,
        Query::Rank(Chart::Hot, 1),
        Query::Rank(Chart::New, 1),
        Query::Rank(Chart::Prestige, 1),
    ] {
        let path = file(dir, key(("page-v3", &query)));
        let data =
            read(&path, 4_000_000).and_then(|bytes| serde_json::from_slice::<Page>(&bytes).ok());
        let list = if let Some(data) = data {
            data
        } else if online {
            match provider.page(&query).await {
                Ok(page) => {
                    if let Ok(data) = serde_json::to_vec(&clean(&page)) {
                        put(dir, &path, &data);
                    }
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
    collected.note = if provider.isolated() {
        format!("{reason}。仅在当前来源的 {sources} 个缓存列表中匹配。")
    } else {
        format!("{reason}。仅在 {sources} 个公开列表、已浏览剧目和本地片库中匹配。")
    };
    Ok(collected)
}
async fn fetch(provider: &Service, q: Query, dir: &Path, offline: bool) -> Reply {
    let cache = file(dir, key(("page-v3", &q)));
    let cached = || {
        read(&cache, 4_000_000)
            .and_then(|b| serde_json::from_slice::<Page>(&b).ok())
            .map(|mut p| {
                p.note = if matches!(q, Query::Detail(_)) {
                    "当前显示缓存，联网后刷新可获取分集"
                } else {
                    "当前显示缓存，联网后可刷新"
                }
                .into();
                p.source = Feed::Cached;
                p
            })
    };
    if offline {
        if let Query::Search(term, 1) = &q {
            return catalogue_search(provider, dir, term, false, "已离线").await;
        }
        return cached().ok_or_else(|| "离线模式下没有此页缓存".into());
    }
    let answer = provider.page(&q).await;
    match answer {
        Ok(p) => {
            if !matches!(q, Query::Search(..))
                && let Ok(bytes) = serde_json::to_vec(&clean(&p))
            {
                put(dir, &cache, &bytes)
            }
            Ok(p)
        }
        Err(yingke_hongguo::Error::App(_) | yingke_hongguo::Error::Empty)
            if matches!(q, Query::Detail(_)) =>
        {
            Err("暂时无法加载分集，请稍后重试".into())
        }
        Err(
            e @ (yingke_hongguo::Error::Authorization
            | yingke_hongguo::Error::Protected
            | yingke_hongguo::Error::Busy
            | yingke_hongguo::Error::Status(401 | 403 | 429)),
        ) => Err(e.to_string()),
        Err(e) => {
            if let Query::Search(term, 1) = &q
                && !provider.isolated()
            {
                let web = matches!(e, yingke_hongguo::Error::Status(444));
                let reason = if web {
                    "全站搜索请求被拒绝（HTTP 444）".into()
                } else {
                    e.to_string()
                };
                return catalogue_search(provider, dir, term, web, &reason).await;
            }
            cached().ok_or_else(|| e.to_string())
        }
    }
}
async fn art(provider: &Service, url: &str, dir: &Path, offline: bool) -> Option<Vec<u8>> {
    let path = file(dir, key(("art", url.split(['?', '#']).next())));
    if let Some(data) = read(&path, 8_000_000) {
        return Some(data);
    }
    if offline {
        return None;
    }
    let data = provider.artwork(url).await.ok()?;
    put(dir, &path, &data);
    Some(data)
}
pub struct Network {
    tx: flume::Sender<Request>,
    pub rx: flume::Receiver<Update>,
    cancel: CancellationToken,
    fetching: HashMap<String, CancellationToken>,
    cache: ImageCache,
    pub images: LruCache<String, Image>,
}
impl Network {
    pub fn start(
        wake: Waker,
        dir: PathBuf,
        offline: bool,
        source: Source,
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
                    let provider = connect(&source, app_data).ok();
                    let slots = Arc::new(Semaphore::new(2));
                    prune(&dir, DISK);
                    let mut n = 0;
                    while let Ok(req) = requests.recv_async().await {
                        if matches!(req, Request::Clean) {
                            prune(&dir, 0);
                            let _ = results.send(Update::Cleared);
                            wake();
                            continue;
                        }
                        let (dir, provider, slots, wake, results) = (
                            dir.clone(),
                            provider.clone(),
                            slots.clone(),
                            wake.clone(),
                            results.clone(),
                        );
                        n += 1;
                        tokio::spawn(async move {
                            let event = match req {
                                Request::Page(id, q, token) => {
                                    let Some(p) = provider else {
                                        let _ =
                                            results.send(Update::page(
                                                id,
                                                Err("无法初始化数据源，请检查接口地址与连接设置"
                                                    .into()),
                                            ));
                                        wake();
                                        return;
                                    };
                                    let details = matches!(&q, Query::Detail(_));
                                    let page = tokio::select! {
                                        biased;
                                        _=token.cancelled()=>return,
                                        page=fetch(&p,q,&dir,offline)=>page
                                    };
                                    // Deliver the requested page before looking up one possible season.
                                    if details
                                        && let Ok(view) = &page
                                        && let Some(other) = yingke_hongguo::candidate(view)
                                    {
                                        let follow = Query::Detail(other.id.clone());
                                        if results.send(Update::page(id, page)).is_err() {
                                            return;
                                        }
                                        wake();
                                        let other = tokio::select! {
                                            biased;
                                            _=token.cancelled()=>return,
                                            r=fetch(&p,follow,&dir,offline)=>r
                                        };
                                        let Some(related) =
                                            other.ok().and_then(|x| x.items.into_iter().next())
                                        else {
                                            return;
                                        };
                                        Update::Sibling(id, Box::new(related))
                                    } else {
                                        Update::page(id, page)
                                    }
                                }
                                Request::Resolve(id, series, ep, quality, token) => {
                                    let result = if let Some(p) = provider.filter(|_| !offline) {
                                        tokio::select! {
                                            biased;
                                            _=token.cancelled()=>return,
                                            stream=p.stream(&series,&ep,quality)=>stream,
                                        }
                                    } else {
                                        Err(yingke_hongguo::Error::Network)
                                    };
                                    let result = match result {
                                        Ok(stream) if stream.bytevc2() => {
                                            tokio::select! {
                                                biased;
                                                _=token.cancelled()=>return,
                                                prepared=yingke_hongguo::prepare_bytevc2(stream, token.clone())=>prepared,
                                            }
                                        }
                                        other => other,
                                    };
                                    Update::Stream(id, token, result)
                                }
                                Request::Comments(id, series, episode, token) => {
                                    let Some(p) = provider.filter(|_| !offline) else {
                                        return;
                                    };
                                    let result = tokio::select! {
                                        biased;
                                        _=token.cancelled()=>return,
                                        res=p.comments(&series,&episode)=>res,
                                    };
                                    Update::Comments(id, token, result)
                                }
                                Request::Art(url, token) => {
                                    let p = provider;
                                    tokio::select! {
                                        biased;
                                        _=token.cancelled()=>return,
                                        value=async{
                                            let _permit=slots.acquire().await.ok()?;
                                            art(p.as_ref()?,&url,&dir,offline).await
                                        }=>Update::Art(url,value)
                                    }
                                }
                                Request::Clean => return,
                            };
                            if results.send(event).is_ok() {
                                wake();
                            }
                            if n % 16 == 0 {
                                prune(&dir, DISK - 16 * 1024 * 1024);
                            }
                        });
                    }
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
    pub fn page(&mut self, id: u64, q: Query) {
        let _ = self
            .tx
            .send(Request::Page(id, q, self.cancel.child_token()));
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
    #[test]
    fn no_persisted_capabilities() {
        let mut p = Page::default();
        p.items.push(yingke_core::Show {
            wide: "https://test.invalid/key?secret".into(),
            ..Default::default()
        });
        assert_eq!(clean(&p).items[0].wide, "https://test.invalid/key");
        assert!(p.items[0].wide.contains("secret"));
    }
}
