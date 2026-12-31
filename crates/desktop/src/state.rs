mod navigation;
mod options;

use crate::{
    mpris::Mpris,
    net::{Network, Update},
    playback::Player,
    tray::SystemTray,
};
use lru::LruCache;
use navigation::{CachedPage, ListItem};
pub use navigation::{Route, Tail};
pub use options::Options;
use options::Watch;
use rune::{AppHandle, TextEdit, Tx, Waker, WindowHandle};
use std::{
    num::NonZeroUsize,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
use yingke_core::{Person, Settings, Show, ThemeMode};
use yingke_hongguo::Page;
use yingke_store::{Library, Store, Write};

pub const EPISODES_PER_BLOCK: usize = 24;
pub struct State {
    pub tray: Option<SystemTray>,
    pub mpris: Option<Mpris>,
    pub options: Options,
    pub store: Store,
    pub lib: Library,
    pub cache_dir: PathBuf,
    pub wake: Option<Waker>,
    pub net: Option<Network>,
    pub route: Route,
    pub back: Vec<Route>,
    pub forward: Vec<Route>,
    pub page: Rc<Page>,
    pages: LruCache<Route, CachedPage>,
    search_people: Vec<Person>,
    rows: Vec<ListItem>,
    number: u32,
    pub tail: Tail,
    pub view_id: u64,
    pub scroll_y: f32,
    pub restore_y: Option<f32>,
    pub generation: u64,
    pub loading: bool,
    pub error: Option<String>,
    /// Draft only. Results and pagination always refer to the submitted route.
    pub search: TextEdit,
    /// Keep the history menu mounted while focus moves to a pressed row.
    pub recent_open: bool,
    pub drawer: bool,
    pub compact: bool,
    pub sidebar_drag: Option<f32>,
    pub editing_dark_theme: Option<bool>,
    pub delete_all: bool,
    pub banner: usize,
    pub batch: usize,
    pub block: usize,
    pub expanded: bool,
    pub show_all: bool,
    pub sort: bool,
    pub alert: Option<(String, Instant)>,
    pub player: Player,
    pub main_window: Option<WindowHandle>,
    pub pip: Option<WindowHandle>,
    pub pip_hovered: bool,
    pip_layout: Option<((u32, u32), f32)>,
    pip_resized: bool,
    pub awake: bool,
    pub full: std::cell::Cell<bool>,
}
impl State {
    pub fn prepare(app: AppHandle<Self>, options: Options) -> impl FnOnce() -> Self {
        let dirs =
            directories::ProjectDirs::from("org", "yingke", "yingke").expect("找不到用户目录");
        let db = dirs.data_dir().join("library.sqlite3");
        let cache = dirs.cache_dir().join("catalogue-v3/mixed");
        let (store, lib) = Store::start(&db).unwrap_or_else(|e| {
            eprintln!("映刻启动失败 · {e}");
            std::process::exit(1)
        });
        let tray = SystemTray::new(app, lib.settings.tray_icon_mode);
        move || Self::init(options, store, lib, cache, tray)
    }
    fn init(
        mut options: Options,
        store: Store,
        lib: Library,
        cache_dir: PathBuf,
        tray: Option<SystemTray>,
    ) -> Self {
        let route = std::mem::take(&mut options.page);
        let search = TextEdit::new(if let Route::Search(q) = &route {
            q.as_str()
        } else {
            ""
        });
        Self {
            tray,
            mpris: None,
            options,
            lib,
            store,
            cache_dir,
            wake: None,
            net: None,
            route,
            back: vec![],
            forward: vec![],
            page: Rc::default(),
            pages: LruCache::new(NonZeroUsize::new(28).unwrap()),
            search_people: Vec::new(),
            rows: Vec::new(),
            number: 1,
            tail: Tail::Idle,
            view_id: 0,
            scroll_y: 0.,
            restore_y: None,
            generation: 0,
            loading: false,
            error: None,
            search,
            recent_open: false,
            drawer: false,
            compact: false,
            sidebar_drag: None,
            editing_dark_theme: None,
            delete_all: false,
            banner: 0,
            batch: 0,
            block: 0,
            expanded: false,
            show_all: false,
            sort: false,
            alert: None,
            player: Player::default(),
            main_window: None,
            pip: None,
            pip_hovered: false,
            pip_layout: None,
            pip_resized: false,
            awake: false,
            full: std::cell::Cell::new(false),
        }
    }
    pub fn shutdown(&mut self, _: &mut Tx) {
        self.shutdown_player();
        if !matches!(self.store.flush(), Ok(true)) {
            eprintln!("保存进度失败")
        }
    }
    pub fn setup(&mut self, wake: Waker) {
        self.wake = Some(wake.clone());
        let (mpris, service) = Mpris::channel(wake.clone());
        self.mpris = Some(mpris);
        self.net = Some(Network::start(
            wake,
            service,
            self.cache_dir.clone(),
            directories::ProjectDirs::from("org", "yingke", "yingke")
                .map(|dirs| dirs.data_dir().join("app"))
                .unwrap_or_else(|| self.cache_dir.join("app")),
        ));
        self.reload(false)
    }
    pub fn settings(&self) -> &Settings {
        &self.lib.settings
    }
    pub fn set_theme_mode(&mut self, mode: ThemeMode) {
        self.lib.settings.theme_mode = mode;
        self.editing_dark_theme = None;
        self.persist();
    }
    pub fn persist(&self) {
        let _ = self
            .store
            .submit(Write::Settings(self.lib.settings.clone()));
    }
    pub fn update_pip_size(&mut self, size: Option<(u32, u32)>, scale: f32) {
        let previous = self.pip_layout;
        self.pip_layout = size.map(|size| (size, scale));
        let (Some((last, last_scale)), Some(size)) = (previous, size) else {
            return;
        };
        let (w, h) = self.player.clock.size;
        if size == last || scale != last_scale || w == 0 || h == 0 {
            return;
        }
        if h > w {
            self.lib.settings.pip_portrait_size = Some(size);
        } else {
            self.lib.settings.pip_landscape_size = Some(size);
        }
        self.pip_resized = true;
    }
    pub fn take_pip(&mut self) -> Option<WindowHandle> {
        self.pip_layout = None;
        if std::mem::take(&mut self.pip_resized) {
            self.persist();
        }
        self.pip.take()
    }
    pub fn notify(&mut self, t: impl Into<String>) {
        self.alert = Some((t.into(), Instant::now() + Duration::from_millis(2700)));
        if let Some(w) = &self.wake {
            w()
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
                    Ok(page) => self.install_page(page),
                    Err(e) => {
                        if self.options.metrics {
                            eprintln!("catalogue error {e}")
                        }
                        if matches!(self.tail, Tail::Loading) {
                            self.tail = Tail::Failed(e);
                        } else {
                            self.error = Some(e);
                            self.update_rows();
                        }
                    }
                }
            }
            Update::Sibling(id, other) if id == self.generation => {
                return self.install_sibling(*other);
            }
            Update::Page(..) | Update::Sibling(..) => return false,
            Update::Stream(session, token, result) => {
                return !token.is_cancelled() && self.resolved(session, result);
            }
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
    pub fn forget(&mut self, id: Option<String>) {
        self.lib.forget(id.as_deref());
        self.update_rows();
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
        if self.route == Route::Saved {
            self.update_rows();
        }
        let _ = self
            .store
            .submit(Write::Favorites(self.lib.favorites.clone()));
        self.notify(if self.lib.favorites.iter().any(|s| s == id) {
            "已加入我的追剧"
        } else {
            "已取消追剧"
        });
    }
    pub fn official_episode(&mut self, id: &str, index: usize) {
        let Some(yingke_core::Media::Official(path)) = self
            .lib
            .shows
            .get(id)
            .and_then(|s| s.episodes.get(index))
            .map(|ep| &ep.source)
        else {
            self.notify("红果没有列出这一集的网页入口");
            return;
        };
        if let Some(url) = yingke_hongguo::public_player(id, path) {
            std::thread::spawn(move || {
                let _ = std::process::Command::new("xdg-open").arg(url).status();
            });
            self.notify("已请求系统浏览器打开红果播放页");
        } else {
            self.notify("这个播放入口已失效，请刷新详情");
        }
    }
    fn remote_start(&mut self, id: &str, watch: Watch) {
        let Some(show) = self.lib.shows.get(id) else {
            self.notify("暂时无法获取分集");
            return;
        };
        let (idx, pos) = match watch {
            Watch::Resume => {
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
            }
            #[cfg(any(test, feature = "test-fixture"))]
            Watch::Episode(n) => {
                let Some(idx) = show.episode_number(n) else {
                    let listed = show.episodes.len();
                    Rc::make_mut(&mut self.page).note =
                        format!("暂时未找到第 {n} 集，请重新加载分集或选择其他集。");
                    if self.options.metrics {
                        eprintln!("requested episode unavailable ep={n} listed={listed}")
                    }
                    return;
                };
                (idx, 0.)
            }
        };
        if show.episodes.is_empty() {
            self.notify("暂时没有可用的分集");
            return;
        }
        self.play(id, idx, pos)
    }
    pub fn resume(&mut self, id: &str) {
        if self
            .lib
            .shows
            .get(id)
            .is_none_or(|show| show.episodes.is_empty())
            && !matches!(&self.route, Route::Detail(other) if other == id)
        {
            self.go(Route::Detail(id.into()));
        }
        if self.loading && matches!(&self.route, Route::Detail(other) if other == id) {
            self.options.watch = Some(Watch::Resume);
        } else {
            self.remote_start(id, Watch::Resume)
        }
    }
    pub fn tick(&mut self, now: f64, tx: &mut Tx) -> bool {
        let mut redraw = self.receive();
        redraw |= self.receive_mpris(tx);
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
            redraw |= self.poll_player(now, tx)
        } else {
            self.sync_mpris();
        }
        let playing = self.route == Route::Player && self.player.playing();
        if let Some(window) = &self.pip {
            if self.player.clock.ended
                || self.player.clock.failed.is_some()
                || self.player.detached()
            {
                window.close();
            } else if window.keeps_awake() != playing {
                window.set_keep_awake(playing);
            }
        }
        let awake = playing && self.pip.is_none();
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
    fn test_state(suffix: &str) -> (tempfile::TempDir, State) {
        let dir = tempfile::Builder::new().prefix(suffix).tempdir().unwrap();
        let (store, lib) = Store::start(&dir.path().join("library.db")).unwrap();
        let opts = Options {
            silent: true,
            ..Default::default()
        };
        let s = State::init(opts, store, lib, dir.path().join("cache"), None);
        (dir, s)
    }
    fn harness(suffix: &str, f: impl FnOnce(&mut State)) {
        let (_dir, mut s) = test_state(suffix);
        f(&mut s);
        assert!(s.store.flush().unwrap());
    }

    #[test]
    fn pip_remembers_resizes_by_video_orientation_across_restart() {
        let (dir, mut s) = test_state("pip");
        s.player.clock.size = (1280, 720);
        s.update_pip_size(Some((320, 180)), 1.);
        assert_eq!(s.settings().pip_landscape_size, None);
        s.update_pip_size(Some((270, 400)), 1.);
        s.player.clock.size = (720, 1280);
        s.update_pip_size(Some((270, 400)), 1.);
        assert_eq!(s.settings().pip_portrait_size, None);
        s.update_pip_size(Some((420, 275)), 1.);
        s.update_pip_size(Some((421, 275)), 1.5);
        s.update_pip_size(None, 1.5);
        s.update_pip_size(Some((420, 274)), 1.5);
        drop(s);

        let (_store, lib) = Store::start(&dir.path().join("library.db")).unwrap();
        assert_eq!(lib.settings.pip_landscape_size, Some((270, 400)));
        assert_eq!(lib.settings.pip_portrait_size, Some((420, 275)));
    }

    #[test]
    fn sidebar_drag_keeps_the_offset_across_layouts_and_restart() {
        use rune::{Env, Runtime};

        let (dir, s) = test_state("sidebar");
        let mut rt = Runtime::new(s, crate::ui::view, (1280., 800.), Env::new(false, 1.));
        let divider = "sidebar-divider";
        let check = |rt: &mut Runtime<State>, window, expected: f32| {
            rt.set_viewport((window, 800.), 1.);
            rt.frame(0.);
            assert!((rt.find(divider).unwrap().0 - expected).abs() <= 1.);
        };
        check(&mut rt, 960., 180.);
        check(&mut rt, 1100., 192.);
        check(&mut rt, 1280., 218.);
        let (x, y) = rt.find(divider).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x + 20., y);
        rt.frame(0.);
        assert_eq!(rt.find(divider).unwrap().0, x + 20.);
        rt.pointer_up(x + 20., y);
        check(&mut rt, 1280., 238.);
        check(&mut rt, 1100., 212.);
        check(&mut rt, 960., 200.);
        rt.set_viewport((800., 800.), 1.);
        rt.frame(0.);
        assert!(rt.find(divider).is_none());
        check(&mut rt, 960., 200.);
        let (x, y) = rt.find(divider).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x + 40., y);
        rt.pointer_up(x + 40., y);
        check(&mut rt, 1280., 248.);
        check(&mut rt, 960., 240.);
        let (x, y) = rt.find(divider).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x - 100., y);
        rt.frame(0.);
        assert!((rt.find(divider).unwrap().0 - 180.).abs() <= 1.);
        rt.cancel_pointer();
        rt.frame(0.);
        assert_eq!(rt.find(divider).unwrap().0, x);
        drop(rt);
        let (_store, lib) = Store::start(&dir.path().join("library.db")).unwrap();
        assert_eq!(lib.settings.sidebar_width_offset, 60.);
    }

    #[test]
    fn independent_theme_choices_survive_mode_changes_and_restart() {
        use rune::{Env, Runtime};
        use yingke_core::ColorTheme;

        let (dir, mut s) = test_state("themes");
        s.go(Route::Settings);
        let mut rt = Runtime::new(s, crate::ui::view, (1280., 800.), Env::new(false, 1.));
        rt.frame(0.);
        let click = |rt: &mut Runtime<State>, key: &str| {
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.);
        };
        assert_eq!(rt.state.settings().tray_icon_mode, ThemeMode::System);
        click(&mut rt, "tray-亮色");
        assert_eq!(rt.state.settings().tray_icon_mode, ThemeMode::Light);
        click(&mut rt, "tray-跟随系统");
        assert_eq!(rt.state.settings().tray_icon_mode, ThemeMode::System);
        click(&mut rt, "tray-暗色");
        click(&mut rt, "theme");
        click(&mut rt, "Everforest Dark");
        click(&mut rt, "深色配色");
        click(&mut rt, "Catppuccin Latte");
        assert_eq!(rt.state.settings().theme_mode, ThemeMode::System);
        assert_eq!(rt.state.settings().light_theme, ColorTheme::EverforestDark);
        assert_eq!(rt.state.settings().dark_theme, ColorTheme::CatppuccinLatte);
        click(&mut rt, "浅色");
        click(&mut rt, "跟随系统");
        rt.set_system_dark(true);
        rt.frame(0.);
        click(&mut rt, "Catppuccin Frappé");
        click(&mut rt, "dark");
        assert_eq!(rt.state.settings().theme_mode, ThemeMode::Light);
        drop(rt);

        let (_store, lib) = Store::start(&dir.path().join("library.db")).unwrap();
        assert_eq!(lib.settings.theme_mode, ThemeMode::Light);
        assert_eq!(lib.settings.tray_icon_mode, ThemeMode::Dark);
        assert_eq!(lib.settings.light_theme, ColorTheme::EverforestDark);
        assert_eq!(lib.settings.dark_theme, ColorTheme::CatppuccinFrappe);
    }
    #[test]
    fn double_click_toggles_full_screen_without_changing_playback() {
        use rune::{Env, Runtime, el::FullScreenRequest};

        let (_dir, mut s) = test_state("stage-clicks");
        s.route = Route::Player;
        s.player.id = "9000001".into();
        s.player.clock.loaded = true;
        s.lib.shows.insert(s.player.id.clone(), Show::default());
        let mut rt = Runtime::new(s, crate::ui::view, (1280., 800.), Env::new(true, 1.));
        let click = |rt: &mut Runtime<State>| {
            rt.pointer_down(400., 300.);
            rt.pointer_up(400., 300.);
            rt.frame(0.);
        };
        rt.frame(0.);
        for (paused, enter_full_screen) in [(false, true), (true, false)] {
            click(&mut rt);
            rt.frame(0.1);
            assert_eq!(rt.state.player.clock.paused, paused);
            assert_eq!(rt.take_full_screen_request(), None);
            click(&mut rt);
            assert_eq!(
                rt.take_full_screen_request(),
                Some(FullScreenRequest::Toggle)
            );
            assert_eq!(rt.state.player.clock.paused, paused);
            rt.set_full_screen(enter_full_screen);
            rt.frame(1.);
            assert_eq!(rt.state.player.clock.paused, paused);

            click(&mut rt);
            rt.frame(1.);
            assert_eq!(rt.state.player.clock.paused, !paused);
            assert_eq!(rt.take_full_screen_request(), None);
        }
        let (x, y) = rt.find("pause").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
        assert!(rt.state.player.clock.paused);
        rt.frame(1.);
        assert!(rt.state.player.clock.paused);
    }
    #[test]
    fn incomplete_detail_is_retried_but_a_full_list_is_reused() {
        use yingke_core::{Episode, Media};
        harness("retry-detail", |s| {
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
            assert!(!s.pages.contains(&route));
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
    fn missing_requested_episode_does_not_change_cached_detail() {
        harness("watch-missing", |s| {
            let route = Route::Detail("9000001".into());
            s.go(route.clone());
            s.options.watch = Some(Watch::Episode(2));
            let show = Show {
                id: "9000001".into(),
                total: 1,
                episodes: vec![yingke_core::Episode {
                    id: "9000002".into(),
                    title: "第 1 集".into(),
                    source: yingke_core::Media::Catalogue { number: 1 },
                }],
                ..Default::default()
            };
            let page = Page {
                items: vec![show],
                note: "原始提示".into(),
                ..Default::default()
            };
            assert!(s.apply_update(Update::page(s.generation, Ok(page))));
            assert!(s.page.note.contains("第 2 集"));
            assert!(s.options.watch.is_none());
            s.go(Route::Home);
            s.go(route);
            assert_eq!(s.page.note, "原始提示");
            assert_eq!(s.page.items[0].episodes.len(), 1);
        });
    }

    #[test]
    fn fresh_detail_resumes_its_real_episode_or_waits_for_selection() {
        use yingke_core::{Episode, Media, Progress};
        harness("resume-switch", |s| {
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
                s.options.watch = Some(Watch::Resume);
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
        harness("manual-search", |s| {
            s.submit_search("  暮色列车  ");
            let results = s.route.clone();
            let generation = s.generation;
            assert_eq!(results, Route::Search("暮色列车".into()));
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
        harness("retry-search", |s| {
            s.submit_search("暮色");
            let generation = s.generation;
            Rc::make_mut(&mut s.page).note = "全站搜索请求被拒绝（HTTP 444）".into();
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
    fn results(ids: std::ops::Range<u32>, more: bool) -> Page {
        Page {
            items: ids
                .map(|id| Show {
                    id: id.to_string(),
                    title: format!("剧目{id}"),
                    total: id,
                    ..Default::default()
                })
                .collect(),
            more,
            ..Default::default()
        }
    }

    #[test]
    fn out_of_order_and_pagination() {
        use yingke_hongguo::Query;
        harness("search", |s| {
            s.submit_search("春");
            s.install_page(results(1..14, true));
            assert_eq!(s.begin_more(), Some(Query::Search("春".into(), 2)));
            let stale = s.generation;
            s.submit_search("春天");
            s.install_page(results(20..33, true));
            let view = s.view_id;
            assert_eq!(s.begin_more(), Some(Query::Search("春天".into(), 2)));
            assert!(s.begin_more().is_none());
            let fresh = s.generation;
            assert!(!s.apply_update(Update::page(stale, Err("过期".into()))));
            assert!(!s.apply_update(Update::page(fresh - 1, Ok(Page::default()))));
            assert!(s.apply_update(Update::page(fresh, Ok(results(31..46, true)))));
            assert_eq!(s.page.items, results(20..46, true).items);
            assert_eq!(s.view_id, view);
            assert_eq!(s.back, [Route::Home]);
            assert_eq!(s.begin_more(), Some(Query::Search("春天".into(), 3)));
            s.install_page(results(20..22, true));
            assert!(!s.page.more);
            assert_eq!(s.list_len(), 26);
            assert!(s.begin_more().is_none());
            s.reload(true);
            s.install_page(results(5..8, true));
            assert_eq!(s.list_len(), 3);
            assert_eq!(s.begin_more(), Some(Query::Search("春天".into(), 2)));
        })
    }

    #[test]
    fn failed_append_retries_the_same_batch_and_empty_results_keep_the_list() {
        harness("retry-append", |s| {
            s.submit_search("春天");
            s.install_page(results(1..17, true));
            let request = s.begin_more().unwrap();
            let failed = s.generation;
            assert!(s.apply_update(Update::page(failed, Err("超时".into()))));
            assert!(matches!(&s.tail, Tail::Failed(error) if error == "超时"));
            assert!(s.error.is_none());
            assert_eq!(s.list_len(), 16);
            assert_eq!(s.begin_more(), Some(request));
            assert!(!s.apply_update(Update::page(failed, Ok(results(17..22, false)))));
            s.install_page(Page::default());
            assert_eq!(s.list_len(), 16);
            assert!(!s.page.more);
        });
    }

    #[test]
    fn stars_append_people_but_actor_pages_append_only_works() {
        use yingke_core::Person;
        harness("actors", |s| {
            let actors = |ids: &[&str]| {
                ids.iter()
                    .map(|id| Person {
                        id: id.to_string(),
                        ..Default::default()
                    })
                    .collect()
            };
            s.go(Route::Stars);
            s.install_page(Page {
                actors: actors(&["1", "2"]),
                more: true,
                ..Default::default()
            });
            s.begin_more().unwrap();
            s.install_page(Page {
                actors: actors(&["2", "3"]),
                ..Default::default()
            });
            assert_eq!(s.page.actors, actors(&["1", "2", "3"]));
            s.go(Route::Actor("2".into()));
            s.install_page(Page {
                actors: actors(&["1"]),
                actor_total: Some(5),
                ..results(0..2, true)
            });
            s.begin_more().unwrap();
            s.install_page(Page {
                actors: actors(&["3"]),
                ..results(2..5, false)
            });
            assert_eq!(s.page.actors, actors(&["1"]));
            assert_eq!(s.page.actor_total, Some(5));
            assert_eq!(s.list_len(), 5);
            s.previous();
            assert_eq!(s.page.actors.len(), 3);
        });
    }

    #[test]
    fn virtual_gallery_restores_the_sorted_list_after_a_detail_visit() {
        use rune::{Env, Runtime};
        use yingke_hongguo::Category;
        let (_dir, mut s) = test_state("gallery");
        s.go(Route::Library(Category::Real, String::new()));
        s.install_page(results(1..81, true));
        s.begin_more().unwrap();
        s.install_page(results(81..161, false));
        s.sort = true;
        s.update_rows();
        let mut rt = Runtime::new(s, crate::ui::view, (1280., 800.), Env::new(false, 1.));
        rt.frame(0.);
        assert_eq!(rt.state.list_item(0).id, "160");
        assert!(rt.find("160").is_some());
        assert!(rt.find("1").is_none());
        rt.update(|s, tx| tx.scroll_to_instant(format!("body{}", s.view_id), 0., 1130.));
        rt.frame(0.);
        rt.frame(0.1);
        let y = rt.state.scroll_y;
        assert!(y > 1000., "offset {y}");
        rt.update(|s, _| s.go(Route::Detail("135".into())));
        rt.frame(0.);
        rt.update(|s, _| s.previous());
        rt.frame(0.);
        rt.frame(0.1);
        assert_eq!(rt.state.list_len(), 160);
        assert_eq!(rt.state.list_item(0).id, "160");
        assert!(
            (rt.state.scroll_y - y).abs() < 2.,
            "expected {y}, got {}",
            rt.state.scroll_y
        );
    }
    #[test]
    fn returning_to_rankings_resumes_after_the_last_batch_when_cache_is_full() {
        use yingke_hongguo::{Chart, Query};
        harness("rankings", |s| {
            for n in 0..27 {
                s.go(Route::Search(n.to_string()));
                s.install_page(Page::default());
            }
            s.go(Route::Charts(Chart::Real));
            s.install_page(results(1..21, true));
            s.begin_more().unwrap();
            s.install_page(results(20..40, true));
            s.scroll_y = 500.;
            s.go(Route::Actor("1".into()));
            s.install_page(Page::default());
            s.previous();
            assert_eq!(s.restore_y, Some(500.));
            assert_eq!(s.page.items, results(1..40, true).items);
            assert_eq!(s.begin_more(), Some(Query::Rank(Chart::Real, 3)));
        });
    }

    #[test]
    fn local_lists_follow_history_deletion_and_favorite_changes() {
        use rune::{Env, Runtime};
        use yingke_core::Progress;
        let (_dir, mut s) = test_state("local-lists");
        for show in results(1..101, false).items {
            s.lib.history.insert(
                show.id.clone(),
                Progress {
                    updated: show.total.into(),
                    ..Default::default()
                },
            );
            s.lib.favorites.push(show.id.clone());
            s.lib.shows.insert(show.id.clone(), show);
        }
        s.go(Route::History);
        let mut rt = Runtime::new(s, crate::ui::view, (880., 660.), Env::new(false, 1.));
        rt.frame(0.);
        assert_eq!(rt.state.list_item(0).id, "100");
        assert!(rt.find("1").is_none());
        let (x, y) = rt.find("forget0").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
        assert_eq!(rt.state.list_item(0).id, "99");
        rt.update(|s, _| s.go(Route::Saved));
        rt.frame(0.);
        assert_eq!(rt.state.list_len(), 100);
        assert!(rt.find("1").is_some());
        assert!(rt.find("100").is_none());
        rt.update(|s, _| s.toggle("1"));
        rt.frame(0.);
        assert_eq!(rt.state.list_item(0).id, "2");
        rt.update(|s, _| s.previous());
        rt.frame(0.);
        assert_eq!(rt.state.list_len(), 99);
    }

    #[test]
    fn late_stream_and_comment_results_are_discarded() {
        harness("late", |s| {
            use tokio_util::sync::CancellationToken;
            use yingke_hongguo::Error;
            s.route = Route::Player;
            s.player.clock.id = 5;
            let current = CancellationToken::new();
            s.player.begin_comment_request(Some(current.clone()));
            assert!(!s.apply_update(Update::Stream(
                4,
                CancellationToken::new(),
                Err(Error::Busy)
            )));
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
    fn empty_search_stays_empty_until_browsed_titles_are_included() {
        harness("empty-search", |s| {
            s.route = Route::Search("暮色".into());
            s.lib.shows.insert(
                "9000001".into(),
                Show {
                    id: "9000001".into(),
                    title: "暮色".into(),
                    ..Default::default()
                },
            );
            s.install_page(Page::default());
            assert_eq!(s.list_len(), 0);
            s.install_page(Page {
                source: yingke_hongguo::Feed::Cached,
                note: "当前只检索公开目录和已浏览剧目".into(),
                ..Default::default()
            });
            assert_eq!(s.list_len(), 1);
        })
    }
}
