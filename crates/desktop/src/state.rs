use crate::{
    net::{Network, Update},
    playback::Player,
    sources::Source,
};
use rune::{FileDialogOptions, TextEdit, Tx, Waker};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use yingke_core::{Settings, Show, import, ipc::Decoder, local_path};
use yingke_hongguo::{Category, Chart, Page, People, Query};
use yingke_store::{Library, Store, Write};

pub const EPISODES_PER_BLOCK: usize = 24;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum Route {
    #[default]
    Home,
    Library(Category, String, u32),
    Charts(Chart, u32),
    Stars(People, u32),
    Actor(String, u32),
    Search(String, u32),
    Detail(String),
    Saved,
    History,
    Local,
    Themes,
    Settings,
    Keys,
    Player,
}
impl Route {
    fn query(&self) -> Option<Query> {
        match self {
            Self::Home => Some(Query::Home),
            Self::Library(c, g, p) => Some(Query::Category(*c, g.clone(), *p)),
            Self::Charts(c, p) => Some(Query::Rank(*c, *p)),
            Self::Actor(id, p) => Some(Query::Actor(id.clone(), *p)),
            Self::Stars(g, p) => Some(Query::Stars(*g, *p)),
            Self::Search(s, p) if !s.is_empty() => Some(Query::Search(s.clone(), *p)),
            Self::Detail(id) if !id.starts_with("local:") => Some(Query::Detail(id.clone())),
            _ => None,
        }
    }
    pub fn page(&self) -> u32 {
        match self {
            Self::Library(_, _, p)
            | Self::Charts(_, p)
            | Self::Search(_, p)
            | Self::Actor(_, p)
            | Self::Stars(_, p) => *p,
            _ => 1,
        }
    }
    pub fn numbered(&self, p: u32) -> Self {
        match self {
            Self::Library(c, g, _) => Self::Library(*c, g.clone(), p),
            Self::Charts(c, _) => Self::Charts(*c, p),
            Self::Actor(id, _) => Self::Actor(id.clone(), p),
            Self::Stars(g, _) => Self::Stars(*g, p),
            Self::Search(q, _) => Self::Search(q.clone(), p),
            _ => self.clone(),
        }
    }
}
#[derive(Default)]
pub struct Options {
    pub offline: bool,
    pub silent: bool,
    pub window: bool,
    pub metrics: bool,
    pub file: Option<PathBuf>,
    pub decoder: Option<Decoder>,
    pub page: Route,
    pub paused: bool,
    pub source: Source,
    /// One-based remote episode. Zero means resume after fetching a fresh detail page.
    pub watch: Option<usize>,
}
impl Options {
    pub fn parse() -> Self {
        Self::from_args(std::env::args_os().skip(1))
    }
    fn from_args(mut args: impl Iterator<Item = std::ffi::OsString>) -> Self {
        let mut o = Self {
            metrics: std::env::var_os("YINGKE_METRICS").is_some(),
            ..Self::default()
        };
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--") => {
                    o.file = args.next().map(PathBuf::from);
                    break;
                }
                Some("--api" | "--api-only") => {
                    o.source = Source::Api {
                        only: arg == "--api-only",
                        root: args
                            .next()
                            .and_then(|v| v.into_string().ok())
                            .unwrap_or_default(),
                    };
                }
                Some("--app") => o.source = Source::Hongguo,
                Some("--stars") => o.page = Route::Stars(People::All, 1),
                Some("--catalog") => o.page = Route::Library(Category::Real, String::new(), 1),
                Some("--actor") => {
                    if let Some(id) = args
                        .next()
                        .and_then(|v| v.into_string().ok())
                        .filter(|s| yingke_hongguo::valid_id(s))
                    {
                        o.page = Route::Actor(id, 1);
                    }
                }
                Some("--offline") => o.offline = true,
                Some("--null-audio") => o.silent = true,
                Some("--window") => o.window = true,
                Some("--paused") => o.paused = true,
                Some("--continue") => o.watch = Some(0),
                Some("--episode") => {
                    o.watch = args
                        .next()
                        .and_then(|n| n.to_string_lossy().parse().ok())
                        .filter(|n| (1..=100000).contains(n))
                }
                Some("--hwdec") => {
                    o.decoder = args
                        .next()
                        .and_then(|v| Decoder::ALL.into_iter().find(|d| v == d.option()))
                }
                Some("--search") => {
                    if let Some(q) = args.next() {
                        let q = q.to_string_lossy();
                        if let Some(id) = yingke_hongguo::series_input(&q) {
                            o.page = Route::Detail(id);
                        } else if !q.contains("://") && !q.trim_start().starts_with('/') {
                            o.page = Route::Search(q.trim().chars().take(80).collect(), 1)
                        }
                    }
                }
                Some("--show") => {
                    if let Some(id) = args
                        .next()
                        .and_then(|s| s.into_string().ok())
                        .filter(|s| yingke_hongguo::valid_id(s))
                    {
                        o.page = Route::Detail(id)
                    }
                }
                Some("--local") => o.page = Route::Local,
                Some("--history") => o.page = Route::History,
                Some(flag) if flag.starts_with("--") => {
                    eprintln!("不支持的启动参数。请使用 yingke --help 查看可用选项。");
                    std::process::exit(2);
                }
                _ => o.file = Some(arg.into()),
            }
        }
        o
    }
}
pub struct State {
    pub options: Options,
    pub store: Store,
    pub lib: Library,
    pub cache_dir: PathBuf,
    pub wake: Option<Waker>,
    pub net: Option<Network>,
    pub route: Route,
    pub back: Vec<Route>,
    pub forward: Vec<Route>,
    pub page: Page,
    pub pages: HashMap<Route, Page>,
    pub generation: u64,
    pub loading: bool,
    pub error: Option<String>,
    /// Draft only. Results and pagination always refer to the submitted route.
    pub search: TextEdit,
    /// Keep the history menu mounted while focus moves to a pressed row.
    pub recent_open: bool,
    pub drawer: bool,
    pub compact: bool,
    pub delete_all: bool,
    pub banner: usize,
    pub batch: usize,
    pub block: usize,
    pub expanded: bool,
    pub show_all: bool,
    pub sort: bool,
    pub alert: Option<(String, Instant)>,
    pub player: Player,
    pub awake: bool,
    pub full: std::cell::Cell<bool>,
}
impl State {
    pub fn new() -> Self {
        let options = Options::parse();
        let dirs =
            directories::ProjectDirs::from("org", "yingke", "yingke").expect("找不到用户目录");
        let (db, cache) = options.source.paths(dirs.data_dir(), dirs.cache_dir());
        let (store, lib) = Store::start(&db).unwrap_or_else(|e| {
            eprintln!("映刻启动失败 · {e}");
            std::process::exit(1)
        });
        Self::init(options, store, lib, cache)
    }
    fn init(options: Options, store: Store, lib: Library, cache_dir: PathBuf) -> Self {
        let route = options.page.clone();
        let search = TextEdit::new(if let Route::Search(q, _) = &route {
            q.as_str()
        } else {
            ""
        });
        Self {
            options,
            lib,
            store,
            cache_dir,
            wake: None,
            net: None,
            route,
            back: vec![],
            forward: vec![],
            page: Page::default(),
            pages: HashMap::new(),
            generation: 0,
            loading: false,
            error: None,
            search,
            recent_open: false,
            drawer: false,
            compact: false,
            delete_all: false,
            banner: 0,
            batch: 0,
            block: 0,
            expanded: false,
            show_all: false,
            sort: false,
            alert: None,
            player: Player::default(),
            awake: false,
            full: std::cell::Cell::new(false),
        }
    }
    pub fn shutdown(&mut self, _: &mut Tx) {
        if self.options.metrics {
            self.player.metrics("quit")
        }
        self.save_position();
        if let Some(mut worker) = self.player.worker.take() {
            worker.shutdown()
        }
        if !matches!(self.store.flush(), Ok(true)) {
            eprintln!("保存进度失败")
        }
    }
    pub fn setup(&mut self, wake: Waker) {
        self.wake = Some(wake.clone());
        if let Ok(Some(path)) = crate::worker_path::bvc2_executable() {
            yingke_hongguo::set_bvc2_binary(path);
        }
        self.net = Some(Network::start(
            wake,
            self.cache_dir.clone(),
            self.options.offline,
            self.options.source.clone(),
            directories::ProjectDirs::from("org", "yingke", "yingke")
                .map(|dirs| dirs.data_dir().join("app"))
                .unwrap_or_else(|| self.cache_dir.join("app")),
        ));
        if self.options.file.is_none() {
            self.reload(false)
        }
    }
    pub fn settings(&self) -> &Settings {
        &self.lib.settings
    }
    pub fn persist(&self) {
        let _ = self
            .store
            .submit(Write::Settings(self.lib.settings.clone()));
    }
    pub fn notify(&mut self, t: impl Into<String>) {
        self.alert = Some((t.into(), Instant::now() + Duration::from_millis(2700)));
        if let Some(w) = &self.wake {
            w()
        }
    }
    pub fn go(&mut self, to: Route) {
        if self.route != to && self.route != Route::Player {
            self.back.push(self.route.clone());
            if self.back.len() > 48 {
                self.back.remove(0);
            }
            self.forward.clear();
        }
        self.move_to(to);
    }
    pub fn previous(&mut self) {
        if self.route == Route::Player {
            let route = self.back.pop().unwrap_or_default();
            self.move_to(route);
        } else if let Some(to) = self.back.pop() {
            self.forward.push(self.route.clone());
            self.move_to(to)
        } else if self.route != Route::Home {
            self.move_to(Route::Home)
        }
    }
    pub fn next(&mut self) {
        if let Some(to) = self.forward.pop() {
            self.back.push(self.route.clone());
            self.move_to(to)
        }
    }
    fn move_to(&mut self, to: Route) {
        self.options.watch = None;
        if self.route == Route::Player && to != Route::Player {
            self.stop_player();
        }
        self.route = to;
        if let Route::Search(q, _) = &self.route {
            self.search = TextEdit::new(q);
        } else if !matches!(self.route, Route::Detail(_) | Route::Actor(..)) {
            self.search = TextEdit::new("");
        }
        self.block = 0;
        self.batch = 0;
        self.banner = 0;
        self.drawer = false;
        self.recent_open = false;
        self.expanded = false;
        self.show_all = false;
        self.delete_all = false;
        self.sort = false;
        self.reload(false);
    }
    pub fn reload(&mut self, force: bool) {
        self.generation += 1;
        self.loading = false;
        self.error = None;
        if let Some(net) = &mut self.net {
            net.cancel();
            net.trim();
        }
        self.page = self.pages.get(&self.route).cloned().unwrap_or_default();
        if !force && self.pages.contains_key(&self.route) {
            return;
        }
        if let Route::Detail(id) = &self.route
            && id.starts_with("local:")
        {
            let id = id.clone();
            if let Err(e) = self.refresh_local(&id) {
                self.error = Some(e)
            }
            return;
        }
        let q = self.route.query();
        if let Some(q) = q
            && let Some(net) = &mut self.net
        {
            self.loading = true;
            net.page(self.generation, q);
        }
    }
    pub fn receive(&mut self) -> bool {
        let mut dirty = false;
        while let Some(event) = self.net.as_ref().and_then(|n| n.rx.try_recv().ok()) {
            dirty |= self.apply_update(event);
        }
        dirty
    }
    fn apply_update(&mut self, event: Update) -> bool {
        match event {
            Update::Page(id, reply) if id == self.generation => {
                self.loading = false;
                match *reply {
                    Ok(page) => {
                        for item in &page.related {
                            self.lib
                                .shows
                                .entry(item.id.clone())
                                .or_insert_with(|| item.clone());
                        }
                        for item in page.items.iter().chain(&page.banners) {
                            let known = self.lib.shows.get(&item.id);
                            if matches!(&self.route,Route::Detail(id) if id==&item.id)
                                || known.is_none_or(|r| {
                                    r.episodes.is_empty()
                                        && ((!item.people.is_empty())
                                            || (r.people.is_empty() && r.total <= item.total))
                                })
                            {
                                self.lib.shows.insert(item.id.clone(), item.clone());
                                if self.lib.favorites.contains(&item.id)
                                    || matches!(self.route, Route::Detail(_))
                                {
                                    self.record(item);
                                }
                            }
                        }
                        if self.options.metrics {
                            eprintln!(
                                "source={:?} entries={} actors={} more={} episodes={}",
                                page.source,
                                page.items.len(),
                                page.actors.len(),
                                page.more,
                                page.items.first().map_or(0, |x| x.episodes.len())
                            );
                            eprintln!(
                                "catalogue ok items={} hero={}",
                                page.items.len(),
                                page.banners.len()
                            )
                        }
                        self.page = page;
                        if self.pages.len() >= 28 {
                            self.pages.clear();
                        }
                        let incomplete = !self.options.offline
                            && matches!(self.options.source, Source::Hongguo)
                            && matches!(self.route, Route::Detail(_))
                            && self
                                .page
                                .items
                                .first()
                                .is_none_or(|show| !show.episodes_complete());
                        if incomplete {
                            self.pages.remove(&self.route);
                        } else {
                            self.pages.insert(self.route.clone(), self.page.clone());
                        }
                        if let Route::Detail(id) = self.route.clone()
                            && let Some(n) = self.options.watch.take()
                        {
                            self.remote_start(&id, n);
                        }
                    }
                    Err(e) => {
                        if self.options.metrics {
                            eprintln!("catalogue error {e}")
                        }
                        self.error = Some(e);
                    }
                }
            }
            Update::Sibling(id, other) if id == self.generation => {
                let Some(root) = self.page.items.first() else {
                    return false;
                };
                if root.group.is_none() || root.group != other.group || root.id == other.id {
                    return false;
                }
                // Save the one verified sibling's poster before dropping its
                // short-lived query parameters from the durable summary.
                if let Some(net) = &mut self.net {
                    net.image(&other.cover, true);
                }
                self.record(&other);
                self.lib.shows.insert(other.id.clone(), *other);
            }
            Update::Page(..) | Update::Sibling(..) => return false,
            Update::Stream(session, result) => return self.resolved(session, result),
            Update::Comments(id, token, result) => {
                return !token.is_cancelled() && self.comments_received(id, result);
            }
            Update::Art(url, data) => {
                let wide = self.page.banners.iter().any(|s| s.wide == url);
                if let Some(net) = &mut self.net {
                    net.received(url, data, wide)
                }
            }
            Update::Cleared => self.notify("已清理封面和目录缓存"),
        }
        true
    }
    pub fn update_recent_menu(&mut self) {
        self.recent_open = self.search.text.is_empty() && !self.lib.recent.is_empty();
    }
    pub fn submit_search(&mut self, q: &str) {
        self.recent_open = false;
        if let Some(id) = yingke_hongguo::series_input(q) {
            self.go(Route::Detail(id));
            return;
        }
        if q.contains("://") || q.trim_start().starts_with('/') {
            self.notify("请粘贴红果详情页或播放页链接。其他视频请用本地片单打开。");
            return;
        }
        let query: String = q
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect();
        if query.is_empty() {
            return;
        }
        self.lib.remember_search(&query);
        let _ = self.store.submit(Write::Recent(self.lib.recent.clone()));
        if matches!(&self.route, Route::Search(term, 1) if *term == query) {
            self.search = TextEdit::new(&query);
            if !self.loading && (self.error.is_some() || !self.page.note.is_empty()) {
                self.reload(true)
            }
        } else if matches!(self.route, Route::Search(..)) {
            self.move_to(Route::Search(query, 1))
        } else {
            self.go(Route::Search(query, 1))
        }
    }
    pub fn forget_search(&mut self, keyword: Option<&str>) {
        self.lib
            .recent
            .retain(|v| keyword.is_some_and(|key| v != key));
        self.update_recent_menu();
        let _ = self.store.submit(Write::Recent(self.lib.recent.clone()));
    }
    pub fn forget(&mut self, id: Option<String>) {
        self.lib.forget(id.as_deref());
        self.delete_all = false;
        let _ = self.store.submit(Write::Forget(id));
    }
    pub fn record(&self, item: &Show) {
        let _ = self.store.submit(Write::Summary(Box::new(item.clone())));
    }
    pub fn toggle(&mut self, id: &str) {
        if let Some(show) = self.lib.shows.get(id) {
            self.record(show)
        } else {
            return;
        }
        self.lib.toggle(id);
        let _ = self
            .store
            .submit(Write::Favorites(self.lib.favorites.clone()));
        self.notify(if self.lib.favorites.iter().any(|s| s == id) {
            "已加入我的追剧"
        } else {
            "已取消追剧"
        });
    }
    pub fn list(&self) -> Vec<&Show> {
        let mut items = match &self.route {
            Route::Saved => self
                .lib
                .favorites
                .iter()
                .filter_map(|id| self.lib.shows.get(id))
                .collect(),
            Route::History => self
                .lib
                .watched()
                .iter()
                .filter_map(|id| self.lib.shows.get(id))
                .collect(),
            Route::Local => {
                let mut v = self
                    .lib
                    .shows
                    .values()
                    .filter(|s| s.local())
                    .collect::<Vec<_>>();
                v.sort_by_key(|s| s.title.as_str());
                v
            }
            Route::Search(q, p)
                if !q.is_empty()
                    && *p == 1
                    && (self.options.offline
                        || !self.page.note.is_empty()
                        || self.error.is_some())
                    && !self.options.source.isolated() =>
            {
                let mut result = self.page.items.iter().collect::<Vec<_>>();
                let mut seen = result.iter().map(|x| &x.id).collect::<HashSet<_>>();
                let mut more = self
                    .lib
                    .shows
                    .values()
                    .filter(|s| s.matches(q) && seen.insert(&s.id))
                    .collect::<Vec<_>>();
                more.sort_by_key(|s| (!s.title.starts_with(q), s.title.as_str()));
                result.extend(more);
                result
            }
            _ => self.page.items.iter().collect::<Vec<_>>(),
        };
        if self.sort {
            items.sort_by_key(|s| std::cmp::Reverse(s.total))
        }
        items
    }
    pub fn bound(&self, id: &str) -> Option<&Show> {
        self.lib
            .shows
            .values()
            .find(|s| s.origin.as_deref() == Some(id) && s.local())
    }
    fn refresh_local(&mut self, id: &str) -> Result<(), String> {
        let old = self.lib.shows.get(id).ok_or("此记录已移除")?;
        let path = local_path(old).ok_or("请先添加可用的视频或片单")?;
        let mut show = import(&path).map_err(|e| e.to_string())?;
        if let Some(group) = &old.group {
            show.group = Some(group.clone());
        }
        if old.origin.is_some() {
            Self::merge(&mut show, old);
            show.origin = old.origin.clone();
        }
        self.lib.shows.insert(id.into(), show);
        Ok(())
    }
    fn merge(show: &mut Show, meta: &Show) {
        show.title = meta.title.clone();
        show.cover = meta.cover.clone();
        show.tags = meta.tags.clone();
        show.intro = meta.intro.clone();
        show.people = meta.people.clone();
        show.group = meta.group.clone();
    }
    pub fn detach(&mut self, id: &str) {
        let Some(prev) = self.bound(id) else { return };
        let item = Self::separate(prev);
        self.record(&item);
        self.lib.shows.insert(item.id.clone(), item);
        self.notify("已解除关联，文件和进度均已保留");
    }
    fn separate(prev: &Show) -> Show {
        if let Some(path) = local_path(prev) {
            if let Ok(item) = import(&path) {
                return item;
            }
            return Show {
                id: prev.id.clone(),
                title: path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                tags: vec!["本地片库".into()],
                ..Default::default()
            };
        }
        prev.clone()
    }
    fn add_local(&mut self, mut show: Show, bind: Option<&str>) -> String {
        if let Some(id) = bind
            && let Some(meta) = self.lib.shows.get(id)
        {
            Self::merge(&mut show, meta);
            show.origin = Some(id.into());
            let mut retired = Vec::new();
            for s in self
                .lib
                .shows
                .values_mut()
                .filter(|s| s.origin.as_deref() == Some(id) && s.id != show.id)
            {
                *s = Self::separate(s);
                retired.push(s.clone());
            }
            for old in retired {
                self.record(&old)
            }
        } else if let Some(old) = self.lib.shows.get(&show.id)
            && old.origin.is_some()
        {
            Self::merge(&mut show, old);
            show.origin = old.origin.clone();
        }
        self.record(&show);
        let id = show.id.clone();
        self.lib.shows.insert(id.clone(), show);
        id
    }
    pub fn open(&mut self, path: &Path, bind: Option<&str>, play: bool) {
        let id = match import(path) {
            Ok(show) => self.add_local(show, bind),
            Err(yingke_core::ImportError::Empty) if path.is_dir() && bind.is_none() => {
                let mut dirs = std::fs::read_dir(path)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .take(100)
                    .collect::<Vec<_>>();
                dirs.sort_by_cached_key(|x| yingke_core::numeric(&x.to_string_lossy()));
                let group = format!(
                    "folder:{}",
                    path.canonicalize().unwrap_or_default().display()
                );
                let ids = dirs
                    .iter()
                    .filter_map(|p| import(p).ok())
                    .map(|mut s| {
                        s.group = Some(group.clone());
                        self.add_local(s, None)
                    })
                    .collect::<Vec<_>>();
                let Some(id) = ids
                    .iter()
                    .filter_map(|id| self.lib.history.get(id).map(|p| (p.updated, id)))
                    .max()
                    .map(|(_, id)| id)
                    .or_else(|| ids.first())
                    .cloned()
                else {
                    self.notify("此目录没有可播放的视频");
                    return;
                };
                id
            }
            Err(e) => {
                self.notify(e.to_string());
                return;
            }
        };
        if play {
            self.resume(&id)
        } else {
            self.go(Route::Detail(id))
        }
    }
    pub fn select(&mut self, tx: &mut Tx, folder: bool, bind: Option<String>) {
        let options = FileDialogOptions {
            title: if bind.is_some() {
                "关联获准使用的本地片源"
            } else if folder {
                "选择含分集的文件夹"
            } else {
                "打开视频或 M3U 片单"
            }
            .into(),
            ..Default::default()
        };
        let callback = move |s: &mut State, answer: rune::FileDialogResult, _: &mut Tx| match answer
        {
            Ok(Some(p)) => s.open(&p, bind.as_deref(), bind.is_none()),
            Ok(None) => {}
            Err(_) => s.notify("无法打开文件选择器，请拖入视频或片单"),
        };
        if folder {
            tx.open_folder(options, callback)
        } else {
            tx.open_file(
                options
                    .filter(
                        "视频和片单",
                        &["video/*", "mp4", "mkv", "m3u", "webm", "mov", "ts"],
                    )
                    .filter("全部文件", &["*"]),
                callback,
            )
        }
    }
    pub fn open_public(&mut self, id: &str, path: &str) {
        if self.options.offline {
            self.notify("离线模式无法打开红果，请先关联本地片源");
            return;
        }
        if let Some(url) = yingke_hongguo::public_player(id, path) {
            std::thread::spawn(move || {
                let _ = std::process::Command::new("xdg-open").arg(url).status();
            });
            self.notify("已请求系统浏览器打开红果播放页");
        } else {
            self.notify("这个播放入口已失效，请刷新详情");
        }
    }
    pub fn official_episode(&mut self, id: &str, index: usize) {
        let path = self
            .lib
            .shows
            .get(id)
            .and_then(|s| s.episodes.get(index))
            .and_then(|ep| match &ep.source {
                yingke_core::Media::Official(path) => Some(path.clone()),
                _ => None,
            });
        if let Some(path) = path {
            self.open_public(id, &path)
        } else {
            self.notify("红果没有列出这一集的网页入口")
        }
    }
    fn remote_start(&mut self, id: &str, n: usize) {
        if self.options.offline {
            self.notify("请联网后再试");
            return;
        }
        let Some(show) = self.lib.shows.get(id) else {
            self.notify("暂时无法获取分集");
            return;
        };
        let (idx, pos) = if n == 0 {
            if let Some(saved) = self.lib.history.get(id).filter(|_| self.settings().resume) {
                let Some(target) = saved.resume_target(show) else {
                    let last = saved.index.saturating_add(1);
                    let message = format!("上次看到第 {last} 集，暂时无法续看，请重新选集");
                    if !matches!(&self.route, Route::Detail(current) if current == id) {
                        self.go(Route::Detail(id.into()));
                    }
                    self.notify(message);
                    return;
                };
                target
            } else {
                (0, 0.)
            }
        } else if let Some(idx) = show.episode_number(n as u32) {
            (idx, 0.)
        } else {
            let listed = show.episodes.len();
            self.page.note = format!("暂时未找到第 {n} 集，请重新加载分集或选择其他集。");
            if self.options.metrics {
                eprintln!("requested episode unavailable ep={n} listed={listed}")
            }
            return;
        };
        if show.episodes.is_empty() {
            self.notify("暂时没有可用的分集");
            return;
        }
        self.play(id, idx, pos)
    }
    pub fn resume(&mut self, id: &str) {
        if !id.starts_with("local:") {
            if let Some(s) = self.bound(id) {
                return self.resume(&s.id.clone());
            }
            if self.options.offline {
                self.notify("离线模式无法播放网络视频");
                return;
            }
            if self
                .lib
                .shows
                .get(id)
                .is_none_or(|show| show.episodes.is_empty())
                && !matches!(&self.route,Route::Detail(other) if other==id)
            {
                self.go(Route::Detail(id.into()));
                if self.loading {
                    self.options.watch = Some(0);
                    return;
                }
            }
            if self.loading && matches!(&self.route,Route::Detail(other) if other==id) {
                self.options.watch = Some(0);
            } else {
                self.remote_start(id, 0)
            }
            return;
        }
        if let Err(e) = self.refresh_local(id) {
            self.notify(e);
            return;
        }
        let item = &self.lib.shows[id];
        let (idx, time) = self
            .lib
            .history
            .get(id)
            .filter(|_| self.settings().resume)
            .map_or((0, 0.), |p| p.resume(item));
        self.play(id, idx, time)
    }
    pub fn tick(&mut self, _now: f64, tx: &mut Tx) -> bool {
        let mut redraw = self.receive();
        if let Some(p) = self.options.file.take() {
            self.open(&p, None, true);
            if self.route != Route::Player {
                self.go(Route::Local);
            }
            redraw = true;
        }
        if let Some(e) = self.store.error() {
            self.notify(e.to_string());
            redraw = true
        }
        if let Some((_, until)) = &self.alert {
            if Instant::now() >= *until {
                self.alert = None;
                redraw = true
            } else {
                tx.wake_after(until.saturating_duration_since(Instant::now()))
            }
        }
        if self.route == Route::Player {
            redraw |= self.poll_player(tx)
        }
        let awake = self.route == Route::Player && self.player.playing();
        if awake != self.awake {
            tx.set_keep_awake(awake);
            self.awake = awake;
        }
        redraw
    }
}
impl Drop for State {
    fn drop(&mut self) {
        self.stop_player();
        let _ = self.store.flush();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn harness(suffix: &str, f: impl FnOnce(&mut State, &Path)) {
        let dir = std::env::temp_dir().join(format!(
            "yingke-{}-{suffix}-{}",
            std::process::id(),
            yingke_store::now()
        ));
        let (store, lib) = Store::start(&dir.join("library.db")).unwrap();
        let opts = Options {
            offline: true,
            silent: true,
            ..Default::default()
        };
        let mut s = State::init(opts, store, lib, dir.join("cache"));
        f(&mut s, &dir);
        assert!(s.store.flush().unwrap());
        drop(s);
        std::fs::remove_dir_all(dir).unwrap()
    }
    #[test]
    fn sources_scope_cache_history_and_available_charts() {
        let parse = |args: &[&str]| Options::from_args(args.iter().map(Into::into)).source;
        let paths = |s: &Source| s.paths(Path::new("data"), Path::new("cache"));
        let builtin = parse(&[]);
        assert!(matches!(builtin, Source::Hongguo));
        assert_eq!(paths(&builtin), paths(&parse(&["--app"])));
        assert_eq!(paths(&builtin), paths(&parse(&["--show", "9000001"])));
        let api = parse(&["--api", "https://example.test"]);
        let only = parse(&["--api-only", "https://example.test"]);
        assert_eq!(builtin.charts(), Chart::ALL);
        assert_eq!(api.charts(), Chart::ALL);
        assert_eq!(
            only.charts(),
            [Chart::Hot, Chart::Real, Chart::Comic, Chart::Ai]
        );
        let (db, cache) = paths(&builtin);
        assert_eq!(db, Path::new("data/library.sqlite3"));
        assert_eq!(cache, Path::new("cache/catalogue-v3/mixed"));
        assert_ne!(db, paths(&api).0);
        assert_ne!(paths(&api).0, paths(&only).0);
        assert_eq!(
            paths(&api),
            paths(&parse(&["--api", "https://example.test/"]))
        );
        assert_ne!(
            paths(&api).0,
            paths(&parse(&["--api", "https://other.test"])).0
        );
        let caches: HashSet<_> = [&builtin, &api, &only].map(|s| paths(s).1).into();
        assert_eq!(caches.len(), 3);
    }
    #[test]
    fn incomplete_detail_is_retried_but_a_full_list_is_reused() {
        use yingke_core::{Episode, Media};
        harness("retry-detail", |s, _| {
            s.options.offline = false;
            let id = "9000001";
            let route = Route::Detail(id.into());
            let page = |count: u32| Page {
                items: vec![Show {
                    id: id.into(),
                    total: 79,
                    episodes: (1..=count)
                        .map(|number| Episode {
                            id: format!("9000{number:03}"),
                            title: String::new(),
                            source: Media::Catalogue { number },
                        })
                        .collect(),
                    ..Default::default()
                }],
                ..Default::default()
            };
            s.go(route.clone());
            assert!(s.apply_update(Update::page(s.generation, Ok(page(3)))));
            assert!(!s.pages.contains_key(&route));
            s.go(Route::Home);
            s.go(route.clone());
            assert!(s.page.items.is_empty());
            assert!(s.apply_update(Update::page(s.generation, Ok(page(79)))));
            s.go(Route::Home);
            s.go(route);
            assert_eq!(s.page.items[0].episode_number(79), Some(78));
            assert_eq!(s.lib.shows[id].episodes.len(), 79);
        });
    }
    #[test]
    fn fresh_detail_resumes_its_real_episode_or_waits_for_selection() {
        use yingke_core::{Episode, Media, Progress};
        harness("resume-switch", |s, _| {
            s.options.offline = false;
            let id = "9000001";
            s.lib.update(
                id,
                Progress {
                    episode_id: "episode:9000001:4".into(),
                    index: 3,
                    position: 37.,
                    ..Default::default()
                },
            );
            s.go(Route::Detail(id.into()));
            let mut show = Show {
                id: id.into(),
                total: 4,
                ..Default::default()
            };
            for number in [1, 4] {
                show.episodes.push(Episode {
                    id: format!("90880{number}"),
                    title: String::new(),
                    source: Media::Catalogue { number },
                });
                s.options.watch = Some(0);
                let page = Page {
                    items: vec![show.clone()],
                    ..Default::default()
                };
                assert!(s.apply_update(Update::page(s.generation, Ok(page))));
                if number == 1 {
                    assert_eq!(s.route, Route::Detail(id.into()));
                    assert!(s.alert.as_ref().unwrap().0.contains("第 4 集"));
                }
            }
            assert_eq!(s.route, Route::Player);
            assert_eq!(s.player.index, 1);
            assert_eq!(s.player.clock.time, 37.);
        });
    }
    #[test]
    fn only_recent_and_explicit_submissions_change_search_results() {
        harness("manual-search", |s, _| {
            s.submit_search("  暮色列车  ");
            let results = s.route.clone();
            let generation = s.generation;
            assert_eq!(results, Route::Search("暮色列车".into(), 1));
            assert_eq!(s.back, [Route::Home]);
            for draft in ["暮色", "晚风", ""] {
                s.search = TextEdit::new(draft);
                s.update_recent_menu();
                assert_eq!(s.recent_open, draft.is_empty());
            }
            s.submit_search("  ");
            assert_eq!(s.route, results);
            assert_eq!(s.generation, generation);
            assert_eq!(s.lib.recent, ["暮色列车"]);
            s.submit_search("晚风过站");
            assert_eq!(s.lib.recent, ["晚风过站", "暮色列车"]);
            s.previous();
            assert_eq!(s.route, Route::Home);
        });
    }
    #[test]
    fn repeated_submit_retries_a_failed_search_once_it_has_finished() {
        harness("retry-search", |s, _| {
            s.submit_search("暮色");
            let generation = s.generation;
            s.page.note = "全站搜索请求被拒绝（HTTP 444）".into();
            s.loading = true;
            s.submit_search("暮色");
            assert_eq!(s.generation, generation);
            s.loading = false;
            s.submit_search("暮色");
            assert_eq!(s.generation, generation + 1);
            assert_eq!(s.lib.recent, ["暮色"]);
            s.submit_search("https://hongguoduanju.com/detail?series_id=7481108346636864536");
            assert_eq!(s.route, Route::Detail("7481108346636864536".into()));
            assert_eq!(s.lib.recent, ["暮色"]);
        });
    }
    #[test]
    fn out_of_order_and_pagination() {
        harness("search", |s, _| {
            s.go(Route::Search("春".into(), 1));
            let stale = s.generation;
            s.go(Route::Search("春天".into(), 1));
            s.go(s.route.numbered(2));
            let fresh = s.generation;
            let result = Page {
                note: "第二页".into(),
                ..Default::default()
            };
            assert!(s.apply_update(Update::page(fresh, Ok(result))));
            assert!(!s.apply_update(Update::page(stale, Err("过期".into()))));
            assert!(!s.apply_update(Update::page(fresh - 1, Ok(Page::default()))));
            assert_eq!(s.route.page(), 2);
            assert!(s.error.is_none());
            assert_eq!(s.page.note, "第二页");
        })
    }
    #[test]
    fn late_stream_and_comment_results_are_discarded() {
        harness("late", |s, _| {
            use tokio_util::sync::CancellationToken;
            use yingke_hongguo::Error;
            s.route = Route::Player;
            s.player.clock.id = 5;
            let current = CancellationToken::new();
            s.player.begin_comment_request(Some(current.clone()));
            assert!(!s.apply_update(Update::Stream(4, Err(Error::Busy))));
            assert!(s.player.clock.failed.is_none());
            assert!(!s.apply_update(Update::Comments(
                4,
                CancellationToken::new(),
                Err(Error::Busy)
            )));
            let gone = CancellationToken::new();
            gone.cancel();
            assert!(!s.apply_update(Update::Comments(5, gone, Err(Error::Busy))));
            assert!(s.apply_update(Update::Comments(5, current, Err(Error::Busy))));
            assert!(!s.apply_update(Update::Comments(
                5,
                CancellationToken::new(),
                Err(Error::Network)
            )));
            assert!(s.player.comment_status.contains("请求过于频繁"));
            assert!(s.player.clock.failed.is_none());
        })
    }
    #[test]
    fn empty_search_stays_empty_until_local_fallback_is_shown() {
        harness("empty-search", |s, _| {
            s.route = Route::Search("暮色".into(), 1);
            s.lib.shows.insert(
                "9000001".into(),
                Show {
                    id: "9000001".into(),
                    title: "暮色".into(),
                    ..Default::default()
                },
            );
            s.options.offline = false;
            assert!(s.list().is_empty());
            s.page.note = "当前只检索公开目录和本地片库".into();
            assert_eq!(s.list().len(), 1);
            s.options.source = Source::Api {
                root: "https://example.test".into(),
                only: true,
            };
            assert!(s.list().is_empty());
        })
    }
    #[test]
    fn resume_and_unbind() {
        harness("season", |s, dir| {
            let base = dir.join("剧集");
            for season in ["S01", "S02"] {
                std::fs::create_dir_all(base.join(season)).unwrap();
                for name in ["E2.mp4", "E10.mp4"] {
                    std::fs::write(base.join(season).join(name), []).unwrap();
                }
            }
            s.open(&base, None, false);
            let first = import(&base.join("S01")).unwrap();
            let second = import(&base.join("S02")).unwrap();
            assert_eq!(s.route, Route::Detail(first.id.clone()));
            let p = yingke_core::Progress {
                index: 1,
                position: 8.5,
                duration: 24.,
                updated: 12,
                episode_id: second.episodes[1].id.clone(),
                ..Default::default()
            };
            s.lib.update(&second.id, p);
            s.open(&base, None, false);
            assert_eq!(s.route, Route::Detail(second.id.clone()));
            assert_eq!(s.lib.history[&second.id].resume(&second), (1, 8.5));
            let id = "7481108346636864536";
            s.lib.shows.insert(
                id.into(),
                Show {
                    id: id.into(),
                    title: "家里家外".into(),
                    ..Default::default()
                },
            );
            s.open(&base.join("S02"), Some(id), false);
            assert_eq!(s.bound(id).unwrap().id, second.id);
            s.detach(id);
            assert!(s.bound(id).is_none());
            assert_eq!(s.lib.shows[&second.id].title, "S02");
            assert_eq!(s.lib.history[&second.id].resume(&second), (1, 8.5));
        })
    }
}
