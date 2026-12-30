use rune::{Image, ImageCache, Live, Tx};
use std::{collections::HashMap, ops::Range, time::Duration};
use yingke_core::{Comment, Settings};
use yingke_hongguo::comment_stickers;

const MAX_EXTRAPOLATION: f64 = 0.35;
pub const STICKER_SIZE: f32 = 22.;

#[derive(Default)]
struct Timeline {
    position: f64,
    frame: f64,
    until: Option<f64>,
    correction: f64,
    paused: bool,
}

impl Timeline {
    fn advance(&mut self, now: f64, sample: Option<f64>, paused: bool, speed: f64) {
        if let Some(until) = self.until
            && !self.paused
        {
            let elapsed = (now.min(until) - self.frame).max(0.);
            self.position += elapsed * speed * (1. + self.correction);
        }
        self.frame = now;
        if let Some(time) = sample {
            if self.until.is_none() {
                self.position = time;
            }
            // Correct jitter over subsequent frames without rewinding visible lines.
            self.correction = (time - self.position).clamp(-0.05, 0.05);
            self.until = Some(now + MAX_EXTRAPOLATION);
        } else if self.paused && !paused && self.until.is_some() {
            self.until = Some(now + MAX_EXTRAPOLATION);
        }
        self.paused = paused;
    }
}

pub struct Caption {
    at: f64,
    pub text: String,
    pub stickers: Vec<(Range<usize>, Image)>,
}

pub struct Line {
    pub index: usize,
    pub offset: Live<[f32; 2]>,
    lane: usize,
    width: f32,
    progress: f64,
}

#[derive(Default)]
pub struct Danmaku {
    pub items: Vec<Caption>,
    pub visible: Vec<Line>,
    clock: Timeline,
    size: (f32, f32),
    rows: usize,
    next: Option<usize>,
}

impl Danmaku {
    pub fn load(&mut self, items: Vec<Comment>, cache: &ImageCache) {
        let mut images = HashMap::new();
        self.items = items
            .into_iter()
            .map(|Comment { at, text }| {
                let mut stickers = Vec::new();
                for (range, png) in comment_stickers(&text) {
                    let tag = &text[range.clone()];
                    let image = images.get(tag).cloned().unwrap_or_else(|| {
                        let image = cache.load(png);
                        images.insert(tag.to_owned(), image.clone());
                        image
                    });
                    stickers.push((range, image));
                }
                Caption { at, text, stickers }
            })
            .collect();
        self.visible.clear();
        self.next = None;
    }

    pub fn seek(&mut self) {
        self.clock.until = None;
        self.next = None;
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        self.size = (width, height);
    }

    pub fn hide(&mut self) {
        self.resize(0., 0.);
        self.visible.clear();
        self.next = None;
    }

    pub fn tick(
        &mut self,
        now: f64,
        sample: Option<f64>,
        paused: bool,
        cfg: &Settings,
        tx: &mut Tx,
    ) -> bool {
        if sample.is_some_and(|t| (t - self.clock.position).abs() > cfg.speed.max(1.)) {
            self.seek();
        }
        let previous = self.clock.position;
        self.clock.advance(now, sample, paused, cfg.speed);
        if !cfg.comments || self.items.is_empty() {
            self.next = None;
            self.visible.clear();
            return false;
        }
        let Some(until) = self.clock.until else {
            return false;
        };
        if self.size.0 <= 0. || self.size.1 <= 0. {
            self.next = None;
            return false;
        }
        let changed = self.update(self.clock.position - previous, cfg);
        if !paused && now < until {
            if !self.visible.is_empty() {
                tx.wake_after(Duration::ZERO);
            } else if let Some(next) = self.next.and_then(|i| self.items.get(i)) {
                let delay =
                    (next.at - self.clock.position) / (cfg.speed * (1. + self.clock.correction));
                if now + delay < until {
                    tx.wake_at(now + delay);
                }
            }
        }
        changed
    }

    fn update(&mut self, elapsed: f64, cfg: &Settings) -> bool {
        let (w, h) = self.size;
        let rows = cfg.rows.min(((h - 90.) / 31.).max(1.) as usize);
        let seconds = 8. / f64::from(cfg.comment_speed);
        let pos = self.clock.position;
        let count = self.visible.len();
        let mut next = if let Some(next) = self.next
            && rows == self.rows
        {
            self.visible.retain_mut(|line| {
                line.progress += elapsed / seconds;
                line.progress < 1.
            });
            next
        } else {
            self.visible.clear();
            self.rows = rows;
            self.items.partition_point(|c| c.at <= pos - seconds)
        };
        let mut changed = self.visible.len() != count;
        while let Some(c) = self.items.get(next).filter(|c| c.at <= pos) {
            let index = next;
            next += 1;
            let lane = index % rows;
            let mut width = c.text.chars().count() as f32 * 19. + 22.;
            for (range, _) in &c.stickers {
                width += STICKER_SIZE - c.text[range.clone()].chars().count() as f32 * 19.;
            }
            let progress = (pos - c.at) / seconds;
            if let Some(front) = self.visible.iter().rev().find(|line| line.lane == lane) {
                // The tightest gap is at entry or at the preceding line's exit.
                let widest = width.max(front.width);
                if front.progress - progress < f64::from((widest + 30.) / (w + widest)) {
                    continue;
                }
            }
            self.visible.push(Line {
                index,
                lane,
                width,
                progress,
                offset: Live::new([0., 0.]),
            });
            changed = true;
        }
        self.next = Some(next);
        for line in &self.visible {
            let x = w - line.progress as f32 * (w + line.width);
            line.offset.set([x, 62. + line.lane as f32 * 31.]);
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlay(times: &[f64]) -> Danmaku {
        let mut d = Danmaku::default();
        d.resize(1000., 600.);
        d.load(
            times
                .iter()
                .map(|&at| Comment {
                    at,
                    text: "列车进站了".into(),
                })
                .collect(),
            &ImageCache::new(std::sync::Arc::new(|| {})),
        );
        d
    }

    #[test]
    fn jitter_does_not_interrupt_scroll_between_video_frames() {
        let mut d = overlay(&[0.]);
        let cfg = Settings::default();
        let mut tx = Tx::default();
        assert!(d.tick(0., Some(0.), false, &cfg, &mut tx));
        let offset = d.visible[0].offset.clone();
        let [mut last, y] = offset.get();
        for i in 1..=120 {
            let now = i as f64 / 120.;
            let sample = match i {
                30 => Some(0.21),
                60 => Some(0.54),
                90 => Some(0.74),
                _ => None,
            };
            assert!(!d.tick(now, sample, false, &cfg, &mut tx));
            let [x, row] = offset.get();
            assert!((1.1..1.25).contains(&(last - x)));
            assert_eq!(row, y);
            last = x;
        }
    }

    #[test]
    fn pause_speed_changes_and_stalls_keep_the_current_position() {
        let mut d = overlay(&[0.]);
        let mut cfg = Settings::default();
        let mut tx = Tx::default();
        d.tick(0., Some(0.), false, &cfg, &mut tx);
        d.tick(0.2, None, true, &cfg, &mut tx);
        let offset = d.visible[0].offset.clone();
        let held = offset.get();
        d.tick(9., Some(0.16), true, &cfg, &mut tx);
        cfg.speed = 2.;
        cfg.comment_speed = 1.5;
        d.tick(10., None, false, &cfg, &mut tx);
        assert_eq!(held, offset.get());
        d.tick(10.1, None, false, &cfg, &mut tx);
        assert!((39.0..43.0).contains(&(held[0] - offset.get()[0])));
        d.tick(10.4, None, false, &cfg, &mut tx);
        let stalled = offset.get();
        d.tick(12., None, false, &cfg, &mut tx);
        assert_eq!(stalled, offset.get());
    }

    #[test]
    fn seek_rebuilds_visible_lines_even_while_paused() {
        let mut d = overlay(&[0., 10.]);
        let cfg = Settings::default();
        let mut tx = Tx::default();
        d.tick(0., Some(12.), true, &cfg, &mut tx);
        assert_eq!(d.visible[0].index, 1);
        d.seek();
        d.tick(1., None, true, &cfg, &mut tx);
        assert_eq!(d.visible[0].index, 1);
        assert!(d.tick(2., Some(1.), true, &cfg, &mut tx));
        assert_eq!(d.visible.len(), 1);
        assert_eq!(d.visible[0].index, 0);
        assert!((d.visible[0].offset.get()[0] - 860.375).abs() < 0.01);
    }

    #[test]
    fn first_line_uses_embedded_stickers_with_an_empty_cache() {
        let mut d = Danmaku::default();
        d.resize(1000., 600.);
        let cache = ImageCache::new(std::sync::Arc::new(|| {}));
        d.load(
            vec![Comment {
                at: 0.,
                text: "好名字[笑哭][笑哭][未知]".into(),
            }],
            &cache,
        );
        let cfg = Settings::default();
        let mut tx = Tx::default();
        d.tick(0., Some(0.), false, &cfg, &mut tx);
        assert_eq!(d.visible[0].width, 7. * 19. + 2. * STICKER_SIZE + 22.);
        let stickers = &d.items[0].stickers;
        assert_eq!(stickers.len(), 2);
        assert_eq!(stickers[0].1.id(), stickers[1].1.id());
        assert_eq!(stickers[0].1.wait().unwrap(), [120, 120]);
    }

    #[test]
    fn crowded_lines_never_appear_midway_through_their_path() {
        let mut d = overlay(&[0., 1.5, 2.]);
        d.items[1].text = "长".repeat(40);
        let cfg = Settings {
            rows: 1,
            ..Settings::default()
        };
        let mut tx = Tx::default();
        for i in 0..=36 {
            let now = i as f64 / 4.;
            d.tick(now, Some(now), false, &cfg, &mut tx);
            assert!(d.visible.iter().all(|line| line.index != 1));
        }
        assert_eq!(d.visible.len(), 1);
        assert_eq!(d.visible[0].index, 2);
    }
}
