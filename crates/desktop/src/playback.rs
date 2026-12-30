mod danmaku;
mod poll;
mod session;

use crate::{
    bridge::Worker,
    state::{Route, State},
};
use danmaku::Danmaku;
pub use danmaku::STICKER_SIZE;
use poll::FirstFrame;
pub(crate) use session::Prepared;
use session::{Opening, Prefetch};
use std::{sync::Arc, time::Instant};
use tokio_util::sync::CancellationToken;
use yingke_core::{
    Clock, Media, Progress,
    ipc::{Command, Decoder, VideoOutput},
};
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

fn expires_within(expiry: Option<u64>, seconds: u64) -> bool {
    expiry.is_some_and(|t| t <= now().max(0) as u64 / 1000 + seconds)
}

pub struct Player {
    pub id: String,
    pub index: usize,
    pub number: u32,
    pub quality: u32,
    bytevc2_downgrade_from: Option<u32>,
    expires: Option<u64>,
    refreshed: bool,
    loading_comments: Option<CancellationToken>,
    pub comment_status: String,
    pub clock: Clock,
    pub worker: Option<Worker>,
    idle_worker: Option<Worker>,
    proxy: Option<yingke_hongguo::MediaProxy>,
    pub panel: Option<Panel>,
    pub scrub: Option<f64>,
    pub folded: bool,
    pub hidden: bool,
    pub entered: Instant,
    pub danmaku: Danmaku,
    recovered: bool,
    pub over: bool,
    opening: Option<Opening>,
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
            bytevc2_downgrade_from: None,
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
            danmaku: Danmaku::default(),
            recovered: false,
            over: false,
            opening: None,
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
    pub(crate) fn begin_comment_request(&mut self, token: Option<CancellationToken>) {
        self.loading_comments = token;
        self.comment_status = if self.loading_comments.is_some() {
            "正在加载在线弹幕…"
        } else {
            "弹幕服务未连接"
        }
        .into()
    }
    pub fn embedded(&self) -> Option<&Worker> {
        self.worker
            .as_ref()
            .filter(|w| w.output == VideoOutput::Embed)
    }
    pub fn detached(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|w| w.output == VideoOutput::Window)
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
    pub fn path(&self) -> String {
        self.worker.as_ref().map(|w| w.path()).unwrap_or_default()
    }
    fn metrics(&self, kind: &str) {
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
    pub fn resize_video(&self, w: f32, h: f32, scale: f32) {
        let (Some(worker), Some(main)) = (self.player.embedded(), &self.wake) else {
            return;
        };
        let size = (
            w.round().max(2.) as i32,
            h.round().max(2.) as i32,
            f64::from(scale),
        );
        let main = main.clone();
        let wake: rune::Waker = match self.pip.clone() {
            Some(window) => Arc::new(move || {
                if window.is_closed() {
                    main();
                } else {
                    window.wake_app();
                }
            }),
            None => main,
        };
        worker.resize(size, wake);
    }
    pub fn set_decoder(&mut self, decoder: Decoder) {
        self.options.decoder = None;
        self.lib.settings.decoder = decoder;
        self.persist();
        if self.route == Route::Player {
            self.restart(self.options.window, false)
        }
    }
    fn save_position(&mut self) {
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
            episode_id: key,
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

    pub fn select_episode(&mut self, id: &str, index: usize) {
        if self.route == Route::Player && self.player.id == id && self.player.index == index {
            self.seek(0.);
            self.pause(false);
            return;
        }
        let time = self
            .lib
            .shows
            .get(id)
            .and_then(|show| self.lib.progress_for(show, index))
            .filter(|progress| self.settings().resume && !progress.completed)
            .map_or(0., |progress| progress.position);
        self.play(id, index, time);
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
        if let Some(mpris) = &self.mpris
            && self.player.clock.loaded
            && self.player.worker.is_some()
        {
            mpris.seeked(t);
        }
        self.player.danmaku.seek();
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
        self.restart(self.player.detached() || self.options.window, false);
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
        if self.player.danmaku.items.is_empty() {
            self.load_comments(true)
        }
    }
    pub fn load_comments(&mut self, force: bool) {
        let p = &mut self.player;
        if self.pip.is_some()
            || !self.lib.settings.comments
            || p.worker.is_none()
            || p.loading_comments.is_some()
            || (!force && !p.comment_status.is_empty())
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
                let n = d.items.len();
                if let Some(net) = &self.net {
                    p.danmaku.load(d.items, &net.cache);
                }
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
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
