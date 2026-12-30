//! Shared model, durable identity, playback state machine and private wire protocol.
pub mod ipc;
mod library;
pub use library::*;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Person {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub avatar: String,
    #[serde(default)]
    pub role: String,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Show {
    pub id: String,
    pub title: String,
    pub intro: String,
    pub cover: String,
    pub wide: String,
    pub tags: Vec<String>,
    pub people: Vec<Person>,
    pub group: Option<String>,
    pub origin: Option<String>,
    pub total: u32,
    pub accessible: Option<u32>,
    pub metric: String,
    pub episodes: Vec<Episode>,
}
impl Show {
    pub fn local(&self) -> bool {
        self.id.starts_with("local:")
    }
    pub fn matches(&self, q: &str) -> bool {
        let q = q.trim().to_lowercase();
        self.title.to_lowercase().contains(&q)
            || self.tags.iter().any(|s| s.to_lowercase().contains(&q))
            || self
                .people
                .iter()
                .any(|p| p.name.to_lowercase().contains(&q))
    }
    pub fn episode_index(&self, id: &str) -> Option<usize> {
        self.episodes.iter().position(|e| e.id == id)
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Episode {
    pub id: String,
    pub title: String,
    pub source: Media,
}
/// Only an explicit user import may create a local file or an arbitrary HTTPS media source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Media {
    File(std::path::PathBuf),
    Https(String),
    /// Temporary loopback proxy owned by the current playback session.
    Loopback(String),
    Official(String),
    /// A series-scoped catalogue entry. No ephemeral media URL in the model.
    Catalogue {
        number: u32,
    },
}
impl Episode {
    pub fn number(&self, index: usize) -> u32 {
        match &self.source {
            Media::Catalogue { number } => *number,
            Media::Official(_) => self
                .id
                .rsplit(':')
                .next()
                .and_then(|x| x.parse().ok())
                .unwrap_or(index as u32 + 1),
            _ => index as u32 + 1,
        }
    }
    pub fn remote(&self) -> bool {
        matches!(&self.source, Media::Official(_) | Media::Catalogue { .. })
    }
}
impl Show {
    pub fn has_catalogue(&self) -> bool {
        self.episodes
            .first()
            .is_some_and(|e| matches!(e.source, Media::Catalogue { .. }))
    }
    pub fn progress_id(&self, index: usize) -> Option<Cow<'_, str>> {
        let episode = self.episodes.get(index)?;
        Some(if episode.remote() {
            Cow::Owned(format!("episode:{}:{}", self.id, episode.number(index)))
        } else {
            Cow::Borrowed(&episode.id)
        })
    }
    pub fn episodes_complete(&self) -> bool {
        self.total > 0
            && self.episodes.len() == self.total as usize
            && self
                .episodes
                .iter()
                .enumerate()
                .all(|(i, ep)| ep.number(i) as usize == i + 1)
    }
    pub fn episode_number(&self, n: u32) -> Option<usize> {
        self.episodes
            .iter()
            .enumerate()
            .position(|(i, e)| e.number(i) == n)
    }
    pub fn next_episode(&self, i: usize) -> Option<usize> {
        let n = self.episodes.get(i)?.number(i);
        self.episodes
            .get(i + 1)
            .filter(|e| Some(e.number(i + 1)) == n.checked_add(1))
            .map(|_| i + 1)
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Progress {
    pub episode_id: String,
    /// Zero-based episode number, even if the published list has gaps.
    pub index: usize,
    pub position: f64,
    pub duration: f64,
    pub completed: bool,
    pub updated: i64,
}
impl Progress {
    pub fn fraction(&self) -> f64 {
        if self.completed {
            1.
        } else if self.duration > 0. {
            (self.position / self.duration).clamp(0., 1.)
        } else {
            0.
        }
    }
    pub fn locate(&self, show: &Show) -> Option<usize> {
        if show.local() {
            return show.episode_index(&self.episode_id);
        }
        let number = u32::try_from(self.index).ok()?.checked_add(1)?;
        let mut candidates = show
            .episodes
            .iter()
            .enumerate()
            .filter(|(i, ep)| ep.remote() && ep.number(*i) == number);
        let (index, _) = candidates.next()?;
        (candidates.next().is_none() && show.progress_id(index)? == self.episode_id)
            .then_some(index)
    }
    pub fn resume_target(&self, show: &Show) -> Option<(usize, f64)> {
        let i = self.locate(show)?;
        if !self.completed {
            return Some((i, self.position.max(0.)));
        }
        if let Some(next) = show.next_episode(i) {
            return Some((next, 0.));
        }
        let episode = &show.episodes[i];
        if episode.remote() && (i + 1 < show.episodes.len() || episode.number(i) < show.total) {
            return None;
        }
        Some((0, 0.))
    }
    pub fn resume(&self, show: &Show) -> (usize, f64) {
        self.resume_target(show).unwrap_or_default()
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub follow_system: bool,
    pub auto_next: bool,
    pub resume: bool,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub fill: bool,
    pub decoder: ipc::Decoder,
    pub comments: bool,
    pub quality: u32,
    pub opacity: f32,
    pub rows: usize,
    pub comment_speed: f32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "slate".into(),
            follow_system: true,
            auto_next: true,
            resume: true,
            volume: 55.,
            muted: false,
            speed: 1.,
            fill: false,
            decoder: ipc::Decoder::Auto,
            comments: true,
            quality: 0,
            opacity: 0.85,
            rows: 5,
            comment_speed: 1.,
        }
    }
}
impl Settings {
    pub fn normalized(mut self) -> Self {
        if !matches!(self.quality, 0 | 360 | 480 | 540 | 720 | 1080 | 2160) {
            self.quality = 0
        }
        self.volume = self.volume.clamp(0., 100.);
        self.speed = self.speed.clamp(0.5, 3.);
        self.opacity = self.opacity.clamp(0.1, 1.);
        self.rows = self.rows.clamp(1, 10);
        self.comment_speed = self.comment_speed.clamp(0.5, 2.);
        self
    }
}
#[derive(Debug, Default, Clone)]
pub struct Clock {
    pub id: u64,
    pub time: f64,
    pub duration: f64,
    pub paused: bool,
    pub loaded: bool,
    pub ended: bool,
    pub audio: Option<f64>,
    pub hwdec: String,
    pub pixfmt: String,
    pub dropped: i64,
    pub size: (u32, u32),
    pub failed: Option<String>,
}
#[derive(Debug, PartialEq)]
pub enum Action {
    Ignore,
    Redraw,
    Advance,
    SourceFailed,
    Failed,
}
impl Clock {
    pub fn apply(&mut self, msg: ipc::Message<ipc::Event>) -> Action {
        use ipc::Event::*;
        if self.id != msg.session || self.ended || self.failed.is_some() {
            return Action::Ignore;
        }
        match msg.body {
            Loaded => self.loaded = true,
            Position { seconds, audio } => {
                self.time = seconds.max(0.);
                self.audio = audio;
            }
            Duration(n) => self.duration = n.max(0.),
            Pause(v) => self.paused = v,
            Format {
                hw,
                pixel,
                width,
                height,
            } => {
                self.hwdec = hw;
                self.pixfmt = pixel;
                self.size = (width, height);
            }
            Dropped(n) => self.dropped = n,
            End if self.loaded => {
                self.ended = true;
                return Action::Advance;
            }
            End => {
                self.failed = Some("视频在加载完成前结束".into());
                return Action::Failed;
            }
            SourceError(e) => {
                self.failed = Some(e);
                return Action::SourceFailed;
            }
            Error(e) => {
                self.failed = Some(e);
                return Action::Failed;
            }
        }
        Action::Redraw
    }
}
pub fn timestamp(secs: f64) -> String {
    let n = secs.max(0.) as u64;
    if n < 3600 {
        format!("{:02}:{:02}", n / 60, n % 60)
    } else {
        format!("{}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ipc::{Event, Message};
    #[test]
    fn stale_and_duplicate_end() {
        let mut c = Clock {
            id: 31,
            ..Default::default()
        };
        assert_eq!(c.apply(Message::new(30, Event::End)), Action::Ignore);
        assert_eq!(
            c.clone().apply(Message::new(31, Event::End)),
            Action::Failed
        );
        c.apply(Message::new(31, Event::Loaded));
        assert_eq!(c.apply(Message::new(31, Event::End)), Action::Advance);
        assert_eq!(c.apply(Message::new(31, Event::End)), Action::Ignore);
    }
    #[test]
    fn source_failure_never_advances_or_requests_another_output() {
        let mut clock = Clock {
            id: 4,
            ..Default::default()
        };
        let error = || Event::SourceError("加载失败".into());
        assert_eq!(clock.apply(Message::new(3, error())), Action::Ignore);
        assert_eq!(clock.apply(Message::new(4, error())), Action::SourceFailed);
        assert_eq!(clock.apply(Message::new(4, Event::End)), Action::Ignore);
        assert!(!clock.ended);
        assert_eq!(clock.failed.as_deref(), Some("加载失败"));
    }
    #[test]
    fn never_resume_wrong_episode() {
        let s = Show {
            episodes: vec![Episode {
                id: "s2-1".into(),
                title: "1".into(),
                source: Media::Official(String::new()),
            }],
            ..Default::default()
        };
        let p = Progress {
            episode_id: "s1-1".into(),
            position: 65.,
            ..Default::default()
        };
        assert_eq!(p.resume(&s), (0, 0.));
        assert_eq!(timestamp(3661.), "1:01:01");
    }
    #[test]
    fn resume_across_sources_requires_a_unique_episode_of_the_same_series() {
        let series = |web| Show {
            id: "9000001".into(),
            total: 5,
            episodes: [1, 4, 5]
                .into_iter()
                .map(|number| Episode {
                    id: if web {
                        format!("public:9000001:{number}")
                    } else {
                        format!("90880{number}")
                    },
                    title: String::new(),
                    source: if web {
                        Media::Official(String::new())
                    } else {
                        Media::Catalogue { number }
                    },
                })
                .collect(),
            ..Default::default()
        };
        for web in [true, false] {
            let from = series(web);
            let mut to = series(!web);
            let mut p = Progress {
                episode_id: from.progress_id(1).unwrap().into_owned(),
                index: 3,
                position: 37.,
                ..Default::default()
            };
            assert_eq!(p.resume_target(&to), Some((1, 37.)));
            let mut renamed = series(false);
            renamed.episodes[1].id = "909904".into();
            renamed.episodes.remove(0);
            assert_eq!(p.resume_target(&renamed), Some((0, 37.)));
            p.completed = true;
            assert_eq!(p.resume_target(&to), Some((2, 0.)));
            to.episodes.pop();
            assert_eq!(p.resume_target(&to), None);
            p.completed = false;
            to.id = "9000002".into();
            assert_eq!(p.resume_target(&to), None);
            to.id = from.id.clone();
            to.episodes.push(to.episodes[1].clone());
            assert_eq!(p.resume_target(&to), None);
            to.episodes.truncate(1);
            assert_eq!(p.resume_target(&to), None);
            p.index = 0;
            assert_eq!(p.resume_target(&from), None);
        }
    }
}
