use super::{Player, expires_within};
use crate::state::State;
use rune::Tx;
use std::time::{Duration, Instant};
use yingke_core::{
    Action, Clock, Settings,
    ipc::{Event, Message, VideoOutput},
};

/// Loading the file, selecting the decoder and importing its first frame
/// have separate time budgets. A seek/resize can briefly clear an imported
/// surface and must not rearm the startup deadline.
#[derive(Default)]
pub(super) struct FirstFrame {
    loaded_at: Option<Instant>,
    imported: bool,
}
impl FirstFrame {
    fn expired(&mut self, now: Instant, can_present: bool, imported: bool) -> bool {
        self.imported |= imported;
        if !can_present || self.imported {
            self.loaded_at = None;
            return false;
        }
        now.saturating_duration_since(*self.loaded_at.get_or_insert(now)) >= Duration::from_secs(15)
    }
}

#[derive(Default)]
struct Changes {
    redraw: bool,
    frame: bool,
    save: bool,
    progress: bool,
}

enum Tick {
    Active(Changes),
    Advance,
    SourceFailed,
    Failed,
}

fn drain_events(
    clock: &mut Clock,
    events: &flume::Receiver<Message<Event>>,
    controls_visible: bool,
) -> Tick {
    let mut changes = Changes::default();
    loop {
        let msg = match events.try_recv() {
            Ok(msg) => msg,
            Err(flume::TryRecvError::Empty) => return Tick::Active(changes),
            Err(flume::TryRecvError::Disconnected) => {
                clock.failed = Some("播放进程已退出".into());
                return Tick::Failed;
            }
        };
        let position = matches!(msg.body, Event::Position { .. });
        let paused = matches!(msg.body, Event::Pause(true));
        match clock.apply(msg) {
            Action::Ignore => continue,
            Action::Advance => return Tick::Advance,
            Action::Failed => return Tick::Failed,
            Action::SourceFailed => return Tick::SourceFailed,
            Action::Redraw => {
                changes.save |= paused;
                changes.progress |= position;
                changes.redraw |= !position || controls_visible;
            }
        }
    }
}

impl Player {
    fn poll_worker(&mut self, now: f64, settings: &Settings, in_tray: bool, tx: &mut Tx) -> Tick {
        let Some(worker) = &mut self.worker else {
            return Tick::Active(Changes::default());
        };
        let update = drain_events(
            &mut self.clock,
            &worker.events,
            !self.hidden || self.panel.is_some(),
        );
        let Tick::Active(mut changes) = update else {
            return update;
        };
        if !self.clock.loaded {
            if worker.output == VideoOutput::Embed {
                worker.discard_frames();
            }
            if worker.started.elapsed() > Duration::from_secs(28) {
                self.clock.failed = Some("视频加载超时".into());
                return Tick::SourceFailed;
            }
            tx.wake_after(Duration::from_millis(500));
            return Tick::Active(changes);
        }
        if worker.output == VideoOutput::Window {
            return Tick::Active(changes);
        }

        let first = worker.count == 0;
        match worker.drain() {
            Err(error) => {
                self.clock.failed = Some(error.to_string());
                return Tick::Failed;
            }
            Ok(submitted) => {
                changes.frame = submitted;
                changes.redraw |= first && submitted;
            }
        }
        if worker.count > 0 && tx.window_key() != Some(crate::PIP_WINDOW) {
            changes.redraw |= self.danmaku.tick(
                now,
                (first || changes.progress).then_some(self.clock.time),
                self.clock.paused,
                settings,
                tx,
            );
        }
        let timed_out = self.startup.expired(
            Instant::now(),
            !in_tray,
            worker.count > 0 && worker.screen.last_import_path().is_some(),
        );
        if worker.screen.last_error().is_some() || timed_out {
            self.clock.failed = Some("当前显示环境无法导入画面".into());
            return Tick::Failed;
        }
        // A paused first frame may be the only video event.
        if !self.startup.imported && !in_tray {
            tx.wake_after(Duration::from_millis(250));
        }
        Tick::Active(changes)
    }

    fn log_tick(&mut self, tick: &Tick, tx: &mut Tx) {
        let kind = match tick {
            Tick::Active(_) => {
                tx.wake_after(Duration::from_secs(1));
                if self.last_log.elapsed() < Duration::from_secs(1) {
                    return;
                }
                "tick"
            }
            Tick::Advance => "eof",
            Tick::Failed | Tick::SourceFailed => "error",
        };
        self.metrics(kind);
        self.last_log = Instant::now();
    }
}

impl State {
    pub fn poll_player(&mut self, now: f64, tx: &mut Tx) -> bool {
        let dirty = self.update_player(now, tx);
        self.sync_mpris();
        dirty
    }

    fn update_player(&mut self, now: f64, tx: &mut Tx) -> bool {
        let mut dirty = self.start_pending(tx);
        let p = &mut self.player;
        let in_tray = self.pip.is_none() && self.tray.as_ref().is_some_and(|tray| tray.hidden);
        let tick = p.poll_worker(now, &self.lib.settings, in_tray, tx);
        if self.options.metrics && p.worker.is_some() {
            p.log_tick(&tick, tx);
        }
        let changes = match tick {
            Tick::Active(changes) => changes,
            Tick::Advance => {
                p.hidden = false;
                if self.lib.settings.auto_next
                    && let Some(next) = self.lib.shows[&p.id].next_episode(p.index)
                {
                    let id = p.id.clone();
                    self.play(&id, next, 0.);
                    if self.player.worker.is_some() {
                        self.start_pending(tx);
                    }
                } else {
                    self.player.idle_worker = self.finish_session();
                }
                return true;
            }
            Tick::Failed | Tick::SourceFailed => {
                let window = p.detached();
                if self.options.metrics {
                    eprintln!("worker error {:?}", p.clock.failed)
                }
                match tick {
                    Tick::SourceFailed if !p.refreshed && expires_within(p.expires, 0) => {
                        let recovered = p.recovered;
                        self.restart(window, recovered);
                        self.player.refreshed = true;
                        self.notify("播放地址已过期，正在刷新");
                    }
                    Tick::Failed if !p.recovered && !window => {
                        self.restart(true, true);
                        self.notify("内嵌播放中断，正在尝试独立窗口");
                    }
                    _ => self.stop_player(),
                }
                return true;
            }
        };
        if changes.frame
            && tx.window_key() != Some(crate::PIP_WINDOW)
            && let Some(window) = &self.pip
        {
            window.wake_app();
        }
        dirty |= changes.redraw;
        let hide = p.playing() && p.panel.is_none() && p.scrub.is_none() && !p.over;
        let idle = Duration::from_millis(2700);
        let elapsed = p.entered.elapsed();
        let hidden = hide && elapsed >= idle;
        if hide && !hidden {
            tx.wake_after(idle.saturating_sub(elapsed).max(Duration::from_millis(1)))
        }
        if hidden != p.hidden {
            dirty = true;
            p.hidden = hidden;
        }
        if changes.save
            || (p.clock.loaded
                && p.last_save.elapsed() > Duration::from_secs(2)
                && p.clock.time != p.last_time)
        {
            self.save_position()
        }
        if changes.progress {
            self.prefetch_next()
        }
        let p = &mut self.player;
        if p.clock.loaded
            && p.worker.is_some()
            && let Some(from) = p.bytevc2_downgrade_from.take()
        {
            let quality = p.quality;
            self.notify(format!("缺少 ByteVC2 转码器，已从 {from}P 降至 {quality}P"));
            dirty = true;
        }
        dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_controls_only_redraw_for_non_position_events_in_the_current_session() {
        let (tx, rx) = flume::unbounded();
        let mut clock = Clock {
            id: 2,
            ..Clock::default()
        };
        tx.send(Message::new(1, Event::Pause(true))).unwrap();
        tx.send(Message::new(
            2,
            Event::Position {
                seconds: 3.,
                audio: None,
            },
        ))
        .unwrap();
        let Tick::Active(changes) = drain_events(&mut clock, &rx, false) else {
            panic!()
        };
        assert!(changes.progress);
        assert!(!changes.save && !changes.redraw);
        tx.send(Message::new(2, Event::Pause(true))).unwrap();
        let Tick::Active(changes) = drain_events(&mut clock, &rx, false) else {
            panic!()
        };
        assert!(changes.save && changes.redraw);
        assert!(!changes.progress);
    }

    #[test]
    fn source_failure_is_distinct_from_a_worker_disconnect() {
        let (tx, rx) = flume::unbounded();
        tx.send(Message::new(3, Event::SourceError("已失效".into())))
            .unwrap();
        drop(tx);
        let mut clock = Clock {
            id: 3,
            ..Clock::default()
        };
        assert!(matches!(
            drain_events(&mut clock, &rx, true),
            Tick::SourceFailed
        ));
        assert_eq!(clock.failed.as_deref(), Some("已失效"));
        let mut clock = Clock::default();
        assert!(matches!(drain_events(&mut clock, &rx, true), Tick::Failed));
        assert_eq!(clock.failed.as_deref(), Some("播放进程已退出"));
    }

    #[test]
    fn hidden_window_does_not_time_out_waiting_for_first_frame() {
        let mut frame = FirstFrame::default();
        let now = Instant::now();
        let at = |s| now + Duration::from_secs(s);
        assert!(!frame.expired(now, true, false));
        assert!(!frame.expired(at(1), false, false));
        assert!(!frame.expired(at(30), false, false));
        assert!(!frame.expired(at(31), true, false));
        assert!(frame.expired(at(46), true, false));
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
