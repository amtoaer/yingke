use crate::{
    APP_ID,
    state::{Route, State},
};
use mpris_server::{Metadata, PlaybackStatus, Player, Time, TrackId, zbus};
use rune::{Tx, Waker};
use std::time::Duration;
use tokio::time::timeout;
use yingke_core::Show;

#[derive(Clone)]
enum Command {
    Raise,
    Quit,
    Fullscreen(bool),
    Step(isize),
    Pause,
    Play,
    Toggle,
    Stop,
    Seek(Time),
    SetPosition(TrackId, Time),
    Volume(f64),
    Rate(f64),
}

#[derive(Clone, Copy, PartialEq)]
struct Snapshot {
    session: Option<u64>,
    status: PlaybackStatus,
    duration: Time,
    loaded: bool,
    volume: f64,
    rate: f64,
    fullscreen: bool,
}

enum Update {
    State(Snapshot),
    Track {
        metadata: Metadata,
        previous: bool,
        next: bool,
    },
    Position(Time),
    Seeked(Time),
}

pub struct Mpris {
    commands: flume::Receiver<Command>,
    updates: flume::Sender<Update>,
    last: Option<Snapshot>,
    position: Time,
}

pub struct Service {
    commands: flume::Sender<Command>,
    updates: flume::Receiver<Update>,
    wake: Waker,
}

impl Mpris {
    pub fn channel(wake: Waker) -> (Self, Service) {
        let (commands, rx) = flume::unbounded();
        let (updates, events) = flume::unbounded();
        (
            Self {
                commands: rx,
                updates,
                last: None,
                position: Time::ZERO,
            },
            Service {
                commands,
                updates: events,
                wake,
            },
        )
    }

    pub fn seeked(&self, seconds: f64) {
        let _ = self.updates.send(Update::Seeked(time(seconds)));
    }
}

impl Service {
    pub async fn run(self) {
        let builder = Player::builder("yingke")
            .identity("映刻")
            .desktop_entry(APP_ID)
            .can_raise(true)
            .can_quit(true)
            .can_set_fullscreen(true)
            .minimum_rate(0.5)
            .maximum_rate(3.);
        let Ok(Ok(player)) = timeout(Duration::from_secs(5), builder.build()).await else {
            return;
        };
        let send = move |cmd| {
            if self.commands.send(cmd).is_ok() {
                (self.wake)();
            }
        };
        let action = |cmd: Command| {
            let send = send.clone();
            move |_: &Player| send(cmd.clone())
        };
        player.connect_raise(action(Command::Raise));
        player.connect_quit(action(Command::Quit));
        player.connect_next(action(Command::Step(1)));
        player.connect_previous(action(Command::Step(-1)));
        player.connect_pause(action(Command::Pause));
        player.connect_play(action(Command::Play));
        player.connect_play_pause(action(Command::Toggle));
        player.connect_stop(action(Command::Stop));
        let sender = send.clone();
        player.connect_set_fullscreen(move |_, full| sender(Command::Fullscreen(full)));
        let sender = send.clone();
        player.connect_seek(move |_, offset| sender(Command::Seek(offset)));
        let sender = send.clone();
        player
            .connect_set_position(move |_, id, pos| sender(Command::SetPosition(id.clone(), pos)));
        let sender = send.clone();
        player.connect_set_volume(move |_, volume| sender(Command::Volume(volume)));
        player.connect_set_rate(move |_, rate| send(Command::Rate(rate)));
        let mut server = player.run();
        loop {
            let update = tokio::select! {
                _ = &mut server => break,
                update = self.updates.recv_async() => update,
            };
            let Ok(update) = update else { break };
            if update.apply(&player).await.is_err() {
                break;
            }
        }
    }
}

impl Update {
    async fn apply(self, player: &Player) -> zbus::Result<()> {
        match self {
            Self::Position(t) => player.set_position(t),
            Self::Seeked(t) => {
                player.set_position(t);
                player.seeked(t).await?;
            }
            Self::Track {
                metadata,
                previous,
                next,
            } => {
                player.set_metadata(metadata).await?;
                player.set_can_go_previous(previous).await?;
                player.set_can_go_next(next).await?;
            }
            Self::State(s) => {
                let running = s.loaded && s.status != PlaybackStatus::Stopped;
                player.set_can_play(s.loaded).await?;
                player.set_can_pause(running).await?;
                player
                    .set_can_seek(running && s.duration > Time::ZERO)
                    .await?;
                player.set_volume(s.volume).await?;
                player.set_rate(s.rate).await?;
                player.set_fullscreen(s.fullscreen).await?;
                player.set_playback_status(s.status).await?;
            }
        }
        Ok(())
    }
}

fn time(seconds: f64) -> Time {
    Time::from_micros((seconds * 1_000_000.).round() as i64)
}

fn track_id(series: &str, number: u32) -> Option<TrackId> {
    TrackId::try_from(format!(
        "/io/github/amtoaer/Yingke/series/{series}/{number}"
    ))
    .ok()
}

fn metadata(show: &Show, number: u32, duration: Time) -> Metadata {
    let Some(id) = track_id(&show.id, number) else {
        return Metadata::new();
    };
    let mut meta = Metadata::builder()
        .trackid(id)
        .title(format!("{} · 第 {number} 集", show.title))
        .album(&show.title)
        .track_number(number as i32);
    if duration > Time::ZERO {
        meta = meta.length(duration);
    }
    if show.cover.starts_with("https://") {
        meta = meta.art_url(&show.cover);
    }
    if !show.people.is_empty() {
        meta = meta.artist(show.people.iter().map(|p| &p.name));
    }
    meta.build()
}

fn can_step(show: &Show, index: usize, delta: isize) -> bool {
    match delta {
        1 => show.next_episode(index).is_some(),
        -1 => index > 0 && show.next_episode(index - 1).is_some(),
        _ => false,
    }
}

impl State {
    pub fn sync_mpris(&mut self) {
        let Some(mpris) = &mut self.mpris else { return };
        if mpris.updates.is_disconnected() {
            self.mpris = None;
            return;
        }
        let p = &self.player;
        let c = &p.clock;
        let active = self.route == Route::Player && c.failed.is_none();
        let settings = &self.lib.settings;
        let snapshot = Snapshot {
            session: active.then_some(c.id),
            status: if !active || c.ended {
                PlaybackStatus::Stopped
            } else if c.paused {
                PlaybackStatus::Paused
            } else {
                PlaybackStatus::Playing
            },
            duration: if active { time(c.duration) } else { Time::ZERO },
            loaded: active && c.loaded,
            volume: if settings.muted {
                0.
            } else {
                settings.volume / 100.
            },
            rate: settings.speed,
            fullscreen: self.full.get(),
        };
        let position = if active && !c.ended {
            time(c.time)
        } else {
            Time::ZERO
        };
        let last = mpris.last.replace(snapshot);
        let new_session = last.is_none_or(|old| old.session != snapshot.session);
        if new_session || position != mpris.position {
            mpris.position = position;
            let _ = mpris.updates.send(Update::Position(position));
        }
        if last == Some(snapshot) {
            return;
        }
        if new_session || last.is_some_and(|old| old.duration != snapshot.duration) {
            let show = self.lib.shows.get(&p.id).filter(|_| active);
            let _ = mpris.updates.send(Update::Track {
                metadata: show
                    .map_or_else(Metadata::new, |s| metadata(s, p.number, snapshot.duration)),
                previous: show.is_some_and(|s| can_step(s, p.index, -1)),
                next: show.is_some_and(|s| can_step(s, p.index, 1)),
            });
        }
        let _ = mpris.updates.send(Update::State(snapshot));
        if new_session && position > Time::ZERO {
            let _ = mpris.updates.send(Update::Seeked(position));
        }
    }

    pub fn receive_mpris(&mut self, tx: &mut Tx) -> bool {
        let mut dirty = false;
        while let Some(command) = self.mpris.as_ref().and_then(|m| m.commands.try_recv().ok()) {
            let p = &self.player;
            let c = &p.clock;
            match command {
                Command::Raise => self.activate_main(None),
                Command::Quit => tx.quit(),
                Command::Fullscreen(full) if full != self.full.get() => {
                    crate::toggle_full_screen(self, tx)
                }
                Command::Volume(v) if v.is_finite() => {
                    self.set_volume(v * 100.);
                    self.persist();
                }
                Command::Rate(rate) if rate.is_finite() && rate != 0. => self.speed(rate),
                _ if self.route != Route::Player => continue,
                Command::Stop => self.previous(),
                _ if c.failed.is_some() => continue,
                Command::Step(delta) => self.mpris_step(delta),
                _ if !c.loaded => continue,
                Command::Toggle => self.toggle_play(),
                Command::Play if c.ended || c.paused => self.pause(false),
                _ if c.ended => continue,
                Command::Pause | Command::Rate(0.) if !c.paused => self.pause(true),
                _ if c.duration <= 0. => continue,
                Command::Seek(offset) => {
                    let target = c.time + offset.as_micros() as f64 / 1_000_000.;
                    if target > c.duration {
                        self.mpris_step(1);
                    } else {
                        self.seek(target);
                    }
                }
                Command::SetPosition(id, pos)
                    if (Time::ZERO..=time(c.duration)).contains(&pos)
                        && track_id(&p.id, p.number).as_ref() == Some(&id) =>
                {
                    self.seek(pos.as_micros() as f64 / 1_000_000.);
                }
                _ => continue,
            }
            dirty = true;
        }
        dirty
    }

    fn mpris_step(&mut self, delta: isize) {
        let p = &self.player;
        let Some(show) = self.lib.shows.get(&p.id) else {
            return;
        };
        if can_step(show, p.index, delta) {
            let paused = p.clock.paused;
            self.step(delta);
            self.player.clock.paused = paused;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yingke_core::{Episode, Media};

    #[test]
    fn track_identity_and_controls_follow_published_episode_numbers() {
        let show = Show {
            id: "9000001".into(),
            title: "暮色列车".into(),
            cover: "https://example.com/cover.jpg".into(),
            episodes: [1, 4, 5]
                .map(|number| Episode {
                    id: format!("item:{number}"),
                    title: String::new(),
                    source: Media::Catalogue { number },
                })
                .into(),
            ..Show::default()
        };
        assert!(!can_step(&show, 0, 1));
        assert!(!can_step(&show, 1, -1));
        assert!(can_step(&show, 1, 1));
        assert!(can_step(&show, 2, -1));
        let track = metadata(&show, show.episodes[1].number(1), time(12.345));
        assert_eq!(track.title(), Some("暮色列车 · 第 4 集"));
        assert_eq!(track.track_number(), Some(4));
        assert_eq!(track.art_url().as_deref(), Some(show.cover.as_str()));
        assert_eq!(track.length(), Some(Time::from_micros(12_345_000)));
        assert_eq!(track.trackid(), track_id(&show.id, 4));
        assert_ne!(track.trackid(), track_id("9000002", 4));
    }
}
