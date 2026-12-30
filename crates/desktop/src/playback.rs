use crate::{
    bridge::Worker,
    state::{EPISODES_PER_BLOCK, Route, State},
};
use rune::Tx;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use yingke_core::{
    Action, Clock, Comment, Episode, Media, Progress, comments,
    ipc::{Command, Decoder, Event, Start, VideoOutput},
};
use yingke_hongguo::{Error, Stream};
use yingke_store::{Write, now};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Info,
    Speed,
    Decoder,
    Comments,
    Quality,
    Keys,
}
/// Loading the file, selecting the decoder and importing its first frame
/// have separate time budgets. A seek/resize can briefly clear an imported
/// surface and must not rearm the startup deadline.
#[derive(Default)]
struct FirstFrame {
    loaded_at: Option<Instant>,
    imported: bool,
}
impl FirstFrame {
    fn expired(&mut self, now: Instant, loaded: bool, imported: bool) -> bool {
        self.imported |= imported;
        if !loaded || self.imported {
            return false;
        }
        now.saturating_duration_since(*self.loaded_at.get_or_insert(now)) >= Duration::from_secs(15)
    }
}
fn wait_for_display(formats: usize, elapsed: Duration) -> bool {
    formats == 0 && elapsed < Duration::from_secs(10)
}
fn prefetch_due(position: f64, duration: f64) -> bool {
    position > 0. && duration > 0. && (position >= duration * 0.7 || duration - position <= 30.)
}

fn expires_within(expiry: Option<u64>, seconds: u64) -> bool {
    expiry.is_some_and(|t| t <= now().max(0) as u64 / 1000 + seconds)
}

struct Prefetch {
    session: u64,
    episode: Episode,
    quality: u32,
    token: CancellationToken,
    result: Option<Result<Stream, Error>>,
}

pub struct Player {
    pub id: String,
    pub index: usize,
    pub number: u32,
    pub quality: u32,
    expires: Option<u64>,
    refreshed: bool,
    loading_comments: Option<CancellationToken>,
    pub comment_status: String,
    pub clock: Clock,
    pub worker: Option<Worker>,
    idle_worker: Option<Worker>,
    pub proxy: Option<yingke_hongguo::MediaProxy>,
    pub panel: Option<Panel>,
    pub scrub: Option<f64>,
    pub folded: bool,
    pub hidden: bool,
    pub entered: Instant,
    pub comments: Vec<Comment>,
    pub clock_seen: Instant,
    pub recovered: bool,
    pub over: bool,
    pending_start: Option<(Instant, String, Start)>,
    resolving: Option<(Start, CancellationToken)>,
    prefetch: Option<Prefetch>,
    pub official_only: bool,
    startup: FirstFrame,
    last_save: Instant,
    last_time: f64,
    last_log: Instant,
}
impl Default for Player {
    fn default() -> Self {
        let t = Instant::now();
        Self {
            id: String::new(),
            index: 0,
            number: 1,
            quality: 0,
            expires: None,
            refreshed: false,
            loading_comments: None,
            comment_status: String::new(),
            clock: Clock::default(),
            worker: None,
            idle_worker: None,
            proxy: None,
            panel: None,
            scrub: None,
            folded: false,
            entered: t,
            hidden: false,
            comments: Vec::new(),
            clock_seen: t,
            recovered: false,
            over: false,
            pending_start: None,
            resolving: None,
            prefetch: None,
            official_only: false,
            startup: FirstFrame::default(),
            last_save: t,
            last_time: -1.,
            last_log: t,
        }
    }
}
impl Player {
    pub fn resolving(&self) -> bool {
        self.resolving.is_some()
    }
    pub(crate) fn begin_comment_request(&mut self, token: Option<CancellationToken>) {
        self.loading_comments = token;
        self.comment_status = if self.loading_comments.is_some() {
            "正在加载在线弹幕…"
        } else {
            "弹幕服务未连接"
        }
        .into()
    }
    pub fn playing(&self) -> bool {
        self.worker.is_some()
            && self.clock.loaded
            && !self.clock.paused
            && !self.clock.ended
            && self.clock.failed.is_none()
    }
    pub fn show(&mut self) {
        self.entered = Instant::now();
        self.hidden = false
    }
    pub fn menu(&mut self, p: Panel) {
        self.show();
        self.panel = if self.panel == Some(p) { None } else { Some(p) }
    }
    pub fn send(&mut self, command: Command) {
        if let Some(w) = &mut self.worker {
            w.send(command);
        }
    }
    pub fn resize(&mut self, w: f32, h: f32, scale: f32) {
        if let Some(v) = &mut self.worker {
            v.resize((
                w.round().max(2.) as i32,
                h.round().max(2.) as i32,
                f64::from(scale),
            ))
        }
    }
    pub fn path(&self) -> String {
        self.worker.as_ref().map(|w| w.path()).unwrap_or_default()
    }
    pub fn metrics(&self, kind: &str) {
        if let Some(w) = &self.worker {
            let c = &self.clock;
            eprintln!(
                "player {kind} session={} ep={} pos={:.3} duration={:.3} audio={} pause={} decoder={} pix={} size={}x{} path={} drops={} frames={} elapsed_ms={} surface={:?} first_frame_ms={}",
                w.session,
                self.number,
                c.time,
                c.duration,
                c.audio
                    .map(|t| format!("{t:.3}"))
                    .unwrap_or_else(|| "none".into()),
                c.paused,
                c.hwdec,
                c.pixfmt,
                c.size.0,
                c.size.1,
                w.path(),
                c.dropped,
                w.count,
                w.started.elapsed().as_millis(),
                w.screen.counts(),
                w.first_frame_ms.unwrap_or(0)
            );
        }
    }
}
impl State {
    pub fn play(&mut self, id: &str, index: usize, position: f64) {
        if !self
            .lib
            .shows
            .get(id)
            .is_some_and(|s| index < s.episodes.len())
        {
            self.notify("暂时没有这一集的播放入口");
            return;
        }
        if self.options.offline
            && matches!(
                self.lib.shows[id].episodes[index].source,
                Media::Https(_) | Media::Official(_) | Media::Catalogue { .. }
            )
        {
            self.notify("离线模式无法播放网络视频");
            return;
        }
        if self.route != Route::Player {
            self.go(Route::Player);
        }
        let pause = std::mem::take(&mut self.options.paused);
        self.launch(id, index, position, pause, self.options.window, false)
    }
    fn launch(
        &mut self,
        id: &str,
        index: usize,
        position: f64,
        pause: bool,
        window: bool,
        recovered: bool,
    ) {
        let cfg = self.settings().clone();
        let session = self.player.clock.id.wrapping_add(1);
        let prefetch = self.player.prefetch.take_if(|next| {
            next.session == session
                && self.player.id == id
                && next.episode == self.lib.shows[id].episodes[index]
                && next.quality == cfg.quality
                && !next.token.is_cancelled()
        });
        let idle_worker = self.finish_session();
        let s = &self.lib.shows[id];
        let e = &s.episodes[index];
        let source = e.source.clone();
        let comments = if let Media::File(p) = &source {
            comments(p)
        } else {
            vec![]
        };
        let open = Start {
            source,
            output: if window {
                VideoOutput::Window
            } else {
                VideoOutput::Embed
            },
            decoder: self.options.decoder.unwrap_or(cfg.decoder),
            position,
            pause,
            speed: cfg.speed,
            volume: cfg.volume,
            muted: cfg.muted,
            null_audio: self.options.silent,
        };
        self.block = index / EPISODES_PER_BLOCK;
        let folded = if self.player.id == id {
            self.player.folded
        } else {
            s.total == 1
        };
        self.player = Player {
            pending_start: Some((Instant::now(), e.id.clone(), open)),
            idle_worker,
            prefetch,
            id: id.into(),
            index,
            number: e.number(index),
            clock: Clock {
                id: session,
                time: position,
                paused: pause,
                ..Clock::default()
            },
            comments,
            folded,
            recovered,
            ..Player::default()
        };
        // A play request may arrive between ticks, including from an immediate
        // local HTTP reply. Wake the UI so the display check also runs for it.
        if let Some(wake) = self.wake.as_ref() {
            wake()
        }
    }

    fn start_pending(&mut self, tx: &mut Tx) -> bool {
        let Some((when, _, open)) = &self.player.pending_start else {
            return false;
        };
        let wait = when.elapsed();
        if open.output == VideoOutput::Embed && std::env::var_os("WAYLAND_DISPLAY").is_some() {
            // Rune's CPU boot can show the window before the Vulkan device is
            // ready. Do not silently select the fallback window on a cold start.
            let count = Worker::import_formats().len();
            if wait_for_display(count, wait) {
                tx.wake_after(Duration::from_millis(80));
                return false;
            }
            if self.options.metrics {
                eprintln!(
                    "display init wait_ms={} import_formats={count}",
                    wait.as_millis()
                );
            }
        }
        let (_, episode_id, mut open) = self
            .player
            .pending_start
            .take()
            .expect("pending start checked");
        let p = &self.player;
        open.pause = p.clock.paused;
        open.speed = self.lib.settings.speed;
        open.volume = self.lib.settings.volume;
        open.muted = self.lib.settings.muted;
        let Some((show, episode)) = self.lib.shows.get(&p.id).and_then(|s| {
            s.episodes
                .get(p.index)
                .filter(|ep| ep.id == episode_id && ep.source == open.source)
                .map(|ep| (s, ep))
        }) else {
            self.cancel_prefetch();
            self.player.clock.failed = Some("分集列表已更新，请返回详情重新选集".into());
            return true;
        };
        if episode.remote() {
            self.record(show);
            let session = p.clock.id;
            if let Some(next) = self.player.prefetch.take()
                && !matches!(&next.result, Some(Ok(media)) if expires_within(media.expires_at, 3))
                && !matches!(next.result, Some(Err(Error::Network | Error::Timeout)))
            {
                self.player.resolving = Some((open, next.token));
                if let Some(result) = next.result {
                    self.resolved(session, result);
                }
                return true;
            }
            if let Some(token) = self.net.as_ref().and_then(|net| {
                net.resolve(
                    session,
                    show.id.clone(),
                    episode.clone(),
                    self.lib.settings.quality,
                )
            }) {
                self.player.resolving = Some((open, token));
            } else {
                self.player.clock.failed = Some("无法启动在线服务".into());
            }
        } else {
            self.open_worker(open)
        }
        true
    }
    pub fn resolved(&mut self, session: u64, stream: Result<Stream, Error>) -> bool {
        let p = &mut self.player;
        if self.route != Route::Player {
            return false;
        }
        if let Some(next) = &mut p.prefetch
            && next.session == session
        {
            next.result = Some(stream);
            return false;
        }
        if p.clock.id != session {
            return false;
        }
        let Some((mut open, token)) = p.resolving.take() else {
            return false;
        };
        if token.is_cancelled() {
            return false;
        }
        match stream {
            Ok(mut media) => {
                let catalogue = matches!(open.source, Media::Catalogue { .. });
                if self.options.metrics {
                    let name = if catalogue {
                        "catalogue"
                    } else {
                        "hongguo-public"
                    };
                    eprintln!(
                        "stream source={name} session={session} ep={} size={}x{} duration={:.3} refreshed={} quality={}",
                        p.number,
                        media.width,
                        media.height,
                        media.seconds,
                        media.refreshed,
                        media.quality
                    );
                }
                p.quality = media.quality;
                p.expires = media.expires_at;
                p.refreshed |= media.refreshed;
                if !catalogue {
                    p.comment_status = "本集暂无弹幕".into()
                }
                if let Some(proxy) = media.take_proxy() {
                    open.source = Media::Loopback(proxy.url().to_string());
                    p.proxy = Some(proxy);
                } else if media.bytevc2() {
                    p.clock.failed = Some("ByteVC2 片源需要转码器支持".into());
                    p.show();
                    return true;
                } else if media.protected() {
                    match yingke_hongguo::MediaProxy::start(media) {
                        Ok(proxy) => {
                            open.source = Media::Loopback(proxy.url().to_string());
                            p.proxy = Some(proxy);
                        }
                        Err(error) => {
                            p.clock.failed = Some(error.to_string());
                            p.show();
                            return true;
                        }
                    }
                } else {
                    p.proxy = None;
                    open.source = Media::Https(media.url);
                }
                open.pause = p.clock.paused;
                open.speed = self.lib.settings.speed;
                open.muted = self.lib.settings.muted;
                open.volume = self.lib.settings.volume;
                self.open_worker(open);
                if catalogue {
                    self.load_comments(false);
                }
            }
            Err(error) => {
                if self.options.metrics {
                    eprintln!(
                        "stream unavailable session={session} ep={} {error}",
                        p.number
                    );
                }
                p.official_only = matches!(error, yingke_hongguo::Error::Official);
                p.clock.failed = Some(if p.official_only {
                    "红果未提供本集的公开片源".into()
                } else {
                    error.to_string()
                });
                p.show();
            }
        }
        true
    }
    fn open_worker(&mut self, open: Start) {
        let p = &mut self.player;
        match Worker::launch(
            p.clock.id,
            open,
            self.wake.clone().unwrap(),
            p.idle_worker.take(),
        ) {
            Ok(w) => p.worker = Some(w),
            Err(e) => p.clock.failed = Some(e.to_string()),
        }
        if self.options.metrics {
            p.metrics("open")
        }
    }
    pub fn restart(&mut self, window: bool, recovered: bool) {
        let id = self.player.id.clone();
        let c = &self.player.clock;
        self.launch(
            &id,
            self.player.index,
            if c.ended { 0. } else { c.time },
            c.paused && !c.ended,
            window,
            recovered,
        )
    }
    pub fn set_decoder(&mut self, decoder: Decoder) {
        self.options.decoder = None;
        self.lib.settings.decoder = decoder;
        self.persist();
        if self.route == Route::Player {
            self.restart(self.options.window, false)
        }
    }
    pub fn save_position(&mut self) {
        let p = &mut self.player;
        if p.worker.is_none()
            || !p.clock.loaded
            || (p.clock.time <= 0. && !p.clock.ended && p.last_time < 0.)
        {
            return;
        }
        let Some(show) = self.lib.shows.get(&p.id) else {
            return;
        };
        let Some(key) = show.progress_id(p.index) else {
            return;
        };
        let pos = Progress {
            episode_id: key.into_owned(),
            index: p.number.saturating_sub(1) as usize,
            position: if p.clock.ended {
                p.clock.duration
            } else {
                p.clock.time
            },
            duration: p.clock.duration,
            completed: p.clock.ended,
            updated: now(),
        };
        p.last_save = Instant::now();
        p.last_time = p.clock.time;
        self.lib.update(&p.id, pos.clone());
        let _ = self.store.submit(Write::Progress(p.id.clone(), pos));
    }
    pub fn shutdown_player(&mut self) {
        if self.options.metrics {
            self.player.metrics("quit")
        }
        self.save_position();
        if let Some(mut worker) = self
            .player
            .worker
            .take()
            .or_else(|| self.player.idle_worker.take())
        {
            worker.shutdown()
        }
        self.stop_player();
    }
    pub fn stop_player(&mut self) {
        drop(self.finish_session());
    }
    fn finish_session(&mut self) -> Option<Worker> {
        self.cancel_prefetch();
        self.player.pending_start = None;
        if let Some(request) = self.player.loading_comments.take() {
            request.cancel()
        }
        if let Some((_, token)) = self.player.resolving.take() {
            token.cancel();
        }
        if self.player.worker.is_some() {
            if self.options.metrics {
                self.player.metrics("close")
            }
            self.save_position();
        }
        let worker = self.player.worker.take().and_then(|mut worker| {
            worker.screen.clear();
            if self.player.clock.failed.is_none()
                && (self.player.clock.ended || worker.send(Command::Unload))
            {
                Some(worker)
            } else {
                None
            }
        });
        self.player.proxy = None;
        worker.or_else(|| self.player.idle_worker.take())
    }
    pub fn step(&mut self, delta: isize) {
        let idx = self.player.index.checked_add_signed(delta);
        let id = self.player.id.clone();
        if let Some(i) = idx.filter(|&i| i < self.lib.shows[&id].episodes.len()) {
            if self.lib.shows[&id].episodes[i]
                .number(i)
                .abs_diff(self.player.number)
                != 1
            {
                self.notify("相邻分集未收录，请从选集面板选择");
                return;
            }
            self.play(&id, i, 0.)
        } else {
            self.notify(if delta < 0 {
                "已经是第一集"
            } else {
                "已经是最后一集"
            })
        }
    }
    pub fn pause(&mut self, value: bool) {
        if self.player.clock.ended || self.player.clock.failed.is_some() {
            self.restart(self.options.window, false);
            return;
        }
        self.player.send(Command::Pause(value));
        self.player.clock.paused = value;
        self.player.show();
        if value {
            self.save_position()
        }
    }
    pub fn toggle_play(&mut self) {
        self.pause(!self.player.clock.paused)
    }
    pub fn seek(&mut self, value: f64) {
        let t = value.clamp(0., (self.player.clock.duration - 0.1).max(0.));
        if self.player.clock.ended {
            self.play(&self.player.id.clone(), self.player.index, t);
            return;
        }
        self.player.send(Command::Seek(t));
        self.player.show();
    }
    pub fn set_volume(&mut self, v: f64) {
        let vol = v.clamp(0., 100.);
        self.lib.settings.volume = vol;
        self.lib.settings.muted = vol == 0.;
        self.player.send(Command::Volume(vol));
        self.player.send(Command::Mute(vol == 0.));
        self.player.show();
    }
    pub fn mute(&mut self) {
        if self.settings().volume == 0. {
            self.set_volume(50.)
        } else {
            self.lib.settings.muted = !self.settings().muted;
            self.player.send(Command::Mute(self.settings().muted));
            self.player.show();
        }
        self.persist();
    }
    pub fn speed(&mut self, v: f64) {
        self.lib.settings.speed = v.clamp(0.5, 3.);
        self.player.send(Command::Speed(self.settings().speed));
        self.player.panel = None;
        self.persist()
    }
    pub fn set_quality(&mut self, n: u32) {
        self.player.panel = None;
        if self.settings().quality == n {
            return;
        }
        self.lib.settings.quality = n;
        self.persist();
        let detached = self
            .player
            .worker
            .as_ref()
            .is_some_and(|w| w.output == VideoOutput::Window);
        self.restart(detached || self.options.window, false);
    }
    pub fn danmaku(&mut self) {
        self.lib.settings.comments = !self.settings().comments;
        self.persist();
        if !self.lib.settings.comments {
            if let Some(req) = self.player.loading_comments.take() {
                req.cancel();
                self.player.comment_status.clear()
            }
            return;
        }
        if self.player.comments.is_empty() {
            if self.player.id.starts_with("local:") {
                self.notify("这一集没有本地弹幕")
            } else {
                self.load_comments(true)
            }
        }
    }
    pub fn load_comments(&mut self, force: bool) {
        let p = &mut self.player;
        if !self.lib.settings.comments
            || self.options.offline
            || p.worker.is_none()
            || p.loading_comments.is_some()
            || (!force && !p.comments.is_empty())
        {
            return;
        }
        let Some(ep) = self
            .lib
            .shows
            .get(&p.id)
            .and_then(|s| s.episodes.get(p.index))
        else {
            return;
        };
        if !matches!(ep.source, Media::Catalogue { .. }) {
            return;
        }
        let token = self
            .net
            .as_ref()
            .and_then(|net| net.comments(p.clock.id, p.id.clone(), ep.id.clone()));
        p.begin_comment_request(token);
    }
    pub fn comments_received(
        &mut self,
        session: u64,
        result: Result<yingke_hongguo::CommentPage, yingke_hongguo::Error>,
    ) -> bool {
        let p = &mut self.player;
        if self.route != Route::Player
            || session != p.clock.id
            || p.loading_comments.take().is_none()
        {
            return false;
        }
        p.comment_status = match result {
            Ok(mut d) => {
                if p.clock.duration > 0. {
                    d.items.retain(|c| c.at <= p.clock.duration);
                }
                p.comments = d.items;
                let n = p.comments.len();
                if self.options.metrics {
                    eprintln!(
                        "comments session={session} count={n} partial={} truncated={}",
                        d.partial, d.truncated
                    )
                }
                if d.partial {
                    format!("在线弹幕  {n} 条 · 部分加载")
                } else if d.truncated {
                    format!("已载入前 {n} 条弹幕")
                } else if n == 0 {
                    "本集暂无在线弹幕".into()
                } else {
                    format!("在线弹幕  {n} 条")
                }
            }
            Err(e) => format!("弹幕加载失败 · {e}"),
        };
        true
    }
    fn cancel_prefetch(&mut self) {
        if let Some(next) = self.player.prefetch.take() {
            next.token.cancel();
        }
    }
    pub fn toggle_auto_next(&mut self) {
        self.lib.settings.auto_next = !self.lib.settings.auto_next;
        if !self.lib.settings.auto_next && self.player.worker.is_some() {
            self.cancel_prefetch();
        }
        self.persist()
    }
    fn prefetch_next(&mut self) {
        let p = &mut self.player;
        let c = &p.clock;
        if p.prefetch.is_some()
            || !self.lib.settings.auto_next
            || self.options.offline
            || !p.playing()
            || p.scrub.is_some()
            || !prefetch_due(c.time, c.duration)
        {
            return;
        }
        let Some(show) = self.lib.shows.get(&p.id) else {
            return;
        };
        let Some(index) = show.next_episode(p.index) else {
            return;
        };
        let episode = &show.episodes[index];
        if !episode.remote() {
            return;
        }
        let session = c.id.wrapping_add(1);
        let quality = self.lib.settings.quality;
        if let Some(net) = &self.net
            && let Some(token) = net.resolve(session, p.id.clone(), episode.clone(), quality)
        {
            p.prefetch = Some(Prefetch {
                session,
                episode: episode.clone(),
                quality,
                token,
                result: None,
            });
        }
    }
    pub fn poll_player(&mut self, tx: &mut Tx) -> bool {
        let mut dirty = self.start_pending(tx);
        let mut advance = false;
        let mut failed = false;
        let mut try_other_window = true;
        let mut save = false;
        let mut progress = false;
        let p = &mut self.player;
        if let Some(w) = &mut p.worker {
            while let Ok(msg) = w.events.try_recv() {
                let clock = matches!(&msg.body, Event::Position { .. });
                let paused = matches!(&msg.body, Event::Pause(true));
                match p.clock.apply(msg) {
                    Action::Ignore => continue,
                    Action::Advance => {
                        advance = true;
                        break;
                    }
                    Action::Failed => {
                        failed = true;
                        break;
                    }
                    Action::SourceFailed => {
                        // Changing the presentation backend cannot fix an
                        // unavailable URL and would send a duplicate request.
                        try_other_window = false;
                        failed = true;
                        break;
                    }
                    Action::Redraw => {
                        save |= paused;
                        if clock {
                            progress = true;
                            p.clock_seen = Instant::now();
                        }
                        dirty |= !clock || !p.hidden || p.panel.is_some()
                    }
                }
            }
            if !failed && !advance && w.events.is_disconnected() && w.events.is_empty() {
                p.clock.failed = Some("播放进程已退出".into());
                failed = true;
            }
            if w.output == VideoOutput::Embed && !failed && !advance && !p.clock.loaded {
                w.discard_frames();
            }
            if w.output == VideoOutput::Embed && !failed && !advance && p.clock.loaded {
                let first = w.count == 0;
                match w.drain() {
                    Err(e) => {
                        p.clock.failed = Some(e.to_string());
                        failed = true
                    }
                    Ok(true) => {
                        dirty |= first || (!p.comments.is_empty() && self.lib.settings.comments)
                    }
                    Ok(false) => {}
                }
                // A paused first frame may be the only video event. Keep the
                // startup watchdog alive until the importer has responded.
                let timed_out = p.startup.expired(
                    Instant::now(),
                    p.clock.loaded,
                    w.screen.last_import_path().is_some(),
                );
                if !p.startup.imported && p.clock.loaded && !failed {
                    tx.wake_after(Duration::from_millis(250));
                }
                if w.screen.last_error().is_some() || timed_out {
                    p.clock.failed = Some("当前显示环境无法导入画面".into());
                    failed = true;
                }
            }
            if !p.clock.loaded && !failed {
                if w.started.elapsed() > Duration::from_secs(28) {
                    p.clock.failed = Some("视频加载超时".into());
                    try_other_window = false;
                    failed = true;
                } else {
                    tx.wake_after(Duration::from_millis(500))
                }
            }
            if self.options.metrics && !failed && !advance {
                tx.wake_after(Duration::from_secs(1));
            }
            if self.options.metrics
                && (p.last_log.elapsed() >= Duration::from_secs(1) || advance || failed)
            {
                p.metrics(if advance {
                    "eof"
                } else if failed {
                    "error"
                } else {
                    "tick"
                });
                p.last_log = Instant::now()
            }
        }
        if failed {
            let window = p
                .worker
                .as_ref()
                .is_some_and(|w| w.output == VideoOutput::Window);
            if self.options.metrics {
                eprintln!("worker error {:?}", p.clock.failed)
            }
            if !try_other_window && !p.refreshed && expires_within(p.expires, 0) {
                let recovered = p.recovered;
                self.restart(window, recovered);
                self.player.refreshed = true;
                self.notify("播放地址已过期，正在刷新");
                return true;
            }
            if try_other_window && !p.recovered && !window {
                self.restart(true, true);
                self.notify("内嵌播放中断，正在尝试独立窗口")
            } else {
                self.stop_player();
            }
            return true;
        }
        if advance {
            let next = self.lib.shows[&p.id].next_episode(p.index);
            let id = p.id.clone();
            self.player.hidden = false;
            if self.settings().auto_next
                && let Some(next) = next
            {
                self.play(&id, next, 0.)
            } else {
                self.player.idle_worker = self.finish_session();
            }
            return true;
        }
        let hide = p.playing() && p.panel.is_none() && p.scrub.is_none() && !p.over;
        let idle = Duration::from_millis(2700);
        let hidden = hide && p.entered.elapsed() >= idle;
        if hide && !hidden {
            tx.wake_after(
                idle.saturating_sub(p.entered.elapsed())
                    .max(Duration::from_millis(1)),
            )
        }
        if hidden != p.hidden {
            dirty = true;
            p.hidden = hidden;
        }
        if save
            || (p.clock.loaded
                && p.last_save.elapsed() > Duration::from_secs(2)
                && p.clock.time != p.last_time)
        {
            self.save_position()
        }
        if progress {
            self.prefetch_next()
        }
        dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefetch_starts_at_seventy_percent_or_with_thirty_seconds_left() {
        assert!(!prefetch_due(10., 0.));
        assert!(!prefetch_due(0., 24.));
        assert!(!prefetch_due(139., 200.));
        assert!(prefetch_due(140., 200.));
        assert!(!prefetch_due(29., 60.));
        assert!(prefetch_due(30., 60.));
    }
    #[test]
    fn stream_expiry_is_in_unix_seconds() {
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert!(!expires_within(Some(seconds + 600), 3));
        assert!(expires_within(Some(seconds + 2), 3));
        assert!(expires_within(Some(seconds - 1), 0));
        assert!(!expires_within(None, 3));
    }
    #[test]
    fn fast_reply_waits_for_display_but_timeout_still_allows_a_window() {
        assert!(super::wait_for_display(0, Duration::ZERO));
        assert!(super::wait_for_display(0, Duration::from_secs(9)));
        assert!(!super::wait_for_display(1, Duration::ZERO));
        assert!(!super::wait_for_display(0, Duration::from_secs(10)));
    }
    #[test]
    fn startup_budget_begins_when_media_loads() {
        let mut frame = FirstFrame::default();
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        assert!(!frame.expired(t, false, false));
        assert!(!frame.expired(at(18), true, false));
        assert!(!frame.expired(at(28), true, false));
        assert!(!frame.expired(at(29), true, true));
        assert!(!frame.expired(at(90), true, false));
        let mut hung = FirstFrame::default();
        assert!(!hung.expired(t, true, false));
        assert!(hung.expired(at(15), true, false));
    }
}
