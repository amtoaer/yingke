use super::{Player, expires_within};
use crate::{
    bridge::Worker,
    state::{EPISODES_PER_BLOCK, Route, State},
};
use rune::Tx;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;
use yingke_core::{
    Clock, Episode, Media,
    ipc::{Command, Decoder, Start, VideoOutput},
};
use yingke_hongguo::{Error, MediaProxy, Stream};

fn wait_for_display(formats: usize, elapsed: Duration) -> bool {
    formats == 0 && elapsed < Duration::from_secs(10)
}
fn prefetch_due(position: f64, duration: f64) -> bool {
    position > 0. && duration > 0. && (position >= duration * 0.7 || duration - position <= 30.)
}

pub(super) enum Opening {
    Waiting {
        since: Instant,
        episode_id: String,
        source: Media,
        output: VideoOutput,
        decoder: Decoder,
    },
    Resolving {
        token: CancellationToken,
        catalogue: bool,
        output: VideoOutput,
        decoder: Decoder,
    },
}

pub(super) struct Prefetch {
    session: u64,
    episode: Episode,
    quality: u32,
    token: CancellationToken,
    result: Option<Result<Prepared, Error>>,
    queued: bool,
}

impl Prefetch {
    fn expired(&self) -> bool {
        matches!(&self.result, Some(Ok(media)) if expires_within(media.expires_at, 3))
    }
}

impl Player {
    pub fn resolving(&self) -> bool {
        matches!(self.opening, Some(Opening::Resolving { .. }))
    }
}

pub(crate) struct Prepared {
    source: Media,
    proxy: Option<MediaProxy>,
    width: u32,
    height: u32,
    seconds: f64,
    quality: u32,
    bytevc2_downgrade_from: Option<u32>,
    expires_at: Option<u64>,
    refreshed: bool,
}

impl Prepared {
    pub(crate) async fn prepare(
        mut media: Stream,
        token: &CancellationToken,
    ) -> Result<Self, Error> {
        if media.bytevc2() {
            media = yingke_hongguo::prepare_bytevc2(media, token.clone()).await?;
        }
        let Stream {
            width,
            height,
            seconds,
            quality,
            bytevc2_downgrade_from,
            expires_at,
            refreshed,
            ..
        } = media;
        let (source, proxy) = if let Some(proxy) = media.take_proxy() {
            (Media::Loopback(proxy.url().to_owned()), Some(proxy))
        } else if media.bytevc2() {
            return Err(Error::App("ByteVC2 片源需要转码器支持".into()));
        } else if media.protected() {
            let proxy = tokio::task::spawn_blocking(move || MediaProxy::start(media))
                .await
                .map_err(|_| Error::Network)??;
            (Media::Loopback(proxy.url().to_owned()), Some(proxy))
        } else {
            (Media::Https(media.url), None)
        };
        Ok(Self {
            source,
            proxy,
            width,
            height,
            seconds,
            quality,
            bytevc2_downgrade_from,
            expires_at,
            refreshed,
        })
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
        let quality = self.lib.settings.quality;
        let session = self.player.clock.id.wrapping_add(1);
        let prefetch = self.player.prefetch.take_if(|next| {
            next.session == session
                && self.player.id == id
                && next.episode == self.lib.shows[id].episodes[index]
                && next.quality == quality
                && !next.token.is_cancelled()
                && !next.expired()
        });
        let worker = if self.player.clock.ended && prefetch.as_ref().is_some_and(|next| next.queued)
        {
            self.save_position();
            self.player.worker.take()
        } else {
            None
        };
        let idle_worker = self.finish_session();
        let s = &self.lib.shows[id];
        let e = &s.episodes[index];
        let opening = Opening::Waiting {
            since: Instant::now(),
            episode_id: e.id.clone(),
            source: e.source.clone(),
            output: if window {
                VideoOutput::Window
            } else {
                VideoOutput::Embed
            },
            decoder: self.options.decoder.unwrap_or(self.lib.settings.decoder),
        };
        self.block = index / EPISODES_PER_BLOCK;
        let folded = if self.player.id == id {
            self.player.folded
        } else {
            s.total == 1
        };
        self.player = Player {
            opening: Some(opening),
            worker,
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

    pub(super) fn start_pending(&mut self, tx: &mut Tx) -> bool {
        let p = &self.player;
        let Some(Opening::Waiting {
            since,
            episode_id,
            source,
            output,
            decoder,
        }) = &p.opening
        else {
            return false;
        };
        let wait = since.elapsed();
        if p.worker.is_none()
            && *output == VideoOutput::Embed
            && std::env::var_os("WAYLAND_DISPLAY").is_some()
        {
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
        let Some((show, episode)) = self.lib.shows.get(&p.id).and_then(|s| {
            s.episodes
                .get(p.index)
                .filter(|ep| ep.id == *episode_id && ep.source == *source)
                .map(|ep| (s, ep))
        }) else {
            self.player.opening = None;
            self.finish_session();
            self.player.clock.failed = Some("分集列表已更新，请返回详情重新选集".into());
            return true;
        };
        self.record(show);
        let session = p.clock.id;
        let catalogue = matches!(source, Media::Catalogue { .. });
        let output = *output;
        let decoder = *decoder;
        let advancing = p.worker.is_some();
        let (token, ready) = if let Some(next) = self.player.prefetch.take()
            && (advancing || !next.expired())
            && !matches!(next.result, Some(Err(Error::Network | Error::Timeout)))
        {
            (next.token, next.result)
        } else if let Some(token) = self.net.as_ref().and_then(|net| {
            net.resolve(
                session,
                show.id.clone(),
                episode.clone(),
                self.lib.settings.quality,
            )
        }) {
            (token, None)
        } else {
            self.player.opening = None;
            self.player.clock.failed = Some("无法启动在线服务".into());
            return true;
        };
        self.player.opening = Some(Opening::Resolving {
            token,
            catalogue,
            output,
            decoder,
        });
        if let Some(result) = ready {
            self.resolved(session, result);
        }
        true
    }

    pub fn resolved(&mut self, session: u64, stream: Result<Prepared, Error>) -> bool {
        let p = &mut self.player;
        if self.route != Route::Player {
            return false;
        }
        if let Some(next) = &mut p.prefetch
            && next.session == session
        {
            if let Ok(media) = &stream
                && !expires_within(media.expires_at, 3)
                && let Some(worker) = &mut p.worker
            {
                next.queued = worker.send(Command::QueueNext(media.source.clone()));
            }
            next.result = Some(stream);
            return false;
        }
        if p.clock.id != session {
            return false;
        }
        let Some(Opening::Resolving {
            token,
            catalogue,
            output,
            decoder,
        }) = p
            .opening
            .take_if(|opening| matches!(opening, Opening::Resolving { .. }))
        else {
            return false;
        };
        if token.is_cancelled() {
            return false;
        }
        match stream {
            Ok(media) => {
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
                p.bytevc2_downgrade_from = media.bytevc2_downgrade_from;
                p.expires = media.expires_at;
                p.refreshed |= media.refreshed;
                if !catalogue {
                    p.comment_status = "本集暂无弹幕".into()
                }
                p.proxy = media.proxy;
                let cfg = &self.lib.settings;
                let open = Start {
                    source: media.source,
                    output,
                    decoder,
                    position: p.clock.time,
                    pause: p.clock.paused,
                    speed: cfg.speed,
                    volume: cfg.volume,
                    muted: cfg.muted,
                    null_audio: self.options.silent,
                };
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
                p.official_only = matches!(error, Error::Official);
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
        if let Some(worker) = &mut p.worker {
            if worker.advance(p.clock.id, open.clone()) {
                if self.options.metrics {
                    p.metrics("advance");
                }
                return;
            }
            p.worker = None;
        }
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
        if let Some(window) = self.take_pip() {
            window.close();
        }
        drop(self.finish_session());
    }
    pub(super) fn finish_session(&mut self) -> Option<Worker> {
        self.cancel_prefetch();
        if let Some(request) = self.player.loading_comments.take() {
            request.cancel()
        }
        if let Some(Opening::Resolving { token, .. }) = self.player.opening.take() {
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

    fn cancel_prefetch(&mut self) {
        if let Some(next) = self.player.prefetch.take() {
            if next.queued {
                self.player.send(Command::CancelNext);
            }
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
    pub(super) fn prefetch_next(&mut self) {
        let p = &mut self.player;
        let c = &p.clock;
        if p.prefetch.is_some()
            || !self.lib.settings.auto_next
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
                queued: false,
            });
        }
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
    fn fast_reply_waits_for_display_but_timeout_still_allows_a_window() {
        assert!(super::wait_for_display(0, Duration::ZERO));
        assert!(super::wait_for_display(0, Duration::from_secs(9)));
        assert!(!super::wait_for_display(1, Duration::ZERO));
        assert!(!super::wait_for_display(0, Duration::from_secs(10)));
    }
}
