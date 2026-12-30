//! Page and cover cache shared by network requests.
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::Mutex;
use yingke_hongguo::{Page, Query};

pub(super) struct DiskCache {
    directory: Arc<Mutex<PathBuf>>,
}

impl DiskCache {
    pub(super) fn new(dir: PathBuf) -> Self {
        Self {
            directory: Arc::new(Mutex::new(dir)),
        }
    }

    async fn access<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&Path) -> T + Send + 'static,
    ) -> Option<T> {
        // Keep writes and eviction ordered even if a request is cancelled during I/O.
        let directory = self.directory.clone().lock_owned().await;
        tokio::task::spawn_blocking(move || operation(&directory))
            .await
            .ok()
    }

    pub(super) async fn prune(&self, budget: u64) {
        self.access(move |dir| prune(dir, budget)).await;
    }

    pub(super) async fn page(&self, query: &Query) -> Option<Page> {
        let id = key(("page-v3", query));
        self.access(move |dir| {
            let data = read(&file(dir, id), 4_000_000)?;
            serde_json::from_slice(&data).ok()
        })
        .await?
    }

    pub(super) async fn save_page(&self, query: &Query, page: &Page) {
        if matches!(query, Query::Search(..)) {
            return;
        }
        let id = key(("page-v3", query));
        let page = clean(page);
        self.access(move |dir| {
            if let Ok(bytes) = serde_json::to_vec(&page) {
                put(dir, &file(dir, id), &bytes);
            }
        })
        .await;
    }

    pub(super) async fn cover(&self, url: &str) -> Option<Vec<u8>> {
        let id = cover_key(url);
        self.access(move |dir| read(&file(dir, id), 8_000_000))
            .await?
    }

    pub(super) async fn save_cover(&self, url: &str, bytes: Vec<u8>) -> Option<Vec<u8>> {
        let id = cover_key(url);
        self.access(move |dir| {
            put(dir, &file(dir, id), &bytes);
            bytes
        })
        .await
    }
}

fn cover_key(url: &str) -> u64 {
    key(("art", url.split(['?', '#']).next()))
}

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

    #[tokio::test]
    async fn disk_round_trip_skips_searches_and_clear_preserves_unrelated_files() {
        let dir = tempfile::tempdir().unwrap();
        let keep = dir.path().join("unrelated");
        fs::write(&keep, b"keep").unwrap();
        let cache = DiskCache::new(dir.path().to_owned());
        let mut page = Page::default();
        page.items.push(yingke_core::Show {
            cover: "https://test.invalid/cover?secret".into(),
            ..Default::default()
        });
        let search = Query::Search("测试".into(), 1);
        cache.save_page(&search, &page).await;
        assert!(cache.page(&search).await.is_none());
        cache.save_page(&Query::Home, &page).await;
        let saved = cache.page(&Query::Home).await.unwrap();
        assert_eq!(saved.items[0].cover, "https://test.invalid/cover");
        assert_eq!(
            cache
                .save_cover(&page.items[0].cover, vec![1, 2])
                .await
                .unwrap(),
            [1, 2]
        );
        assert_eq!(cache.cover(&saved.items[0].cover).await.unwrap(), [1, 2]);
        cache.prune(0).await;
        assert!(cache.page(&Query::Home).await.is_none());
        assert!(cache.cover(&saved.items[0].cover).await.is_none());
        assert_eq!(fs::read(keep).unwrap(), b"keep");
    }
}
