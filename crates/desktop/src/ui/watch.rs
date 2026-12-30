mod controls;
mod panel;

use super::{S, T, btn, button, chip, clip, episodes, hint, label, line, role, rule, space, toast};
use crate::{
    icons::{CROSS, EXTERNAL, GEAR, KEYS, NEXT, PLAY, SAVE, SAVED},
    playback::{Panel, STICKER_SIZE},
    theme,
};
use rune::{
    DoubleTapRecognizer, El, RecognizerOutput, ScrollSpec, SurfaceFit, TapRecognizer, Tx, col, el,
    row,
};
use yingke_core::{Show, ipc::VideoOutput};

fn side_panel(s: &S, t: T, w: f32, h: f32, x: &Show, narrow: bool) -> El {
    let pad = if narrow { 14. } else { 21. };
    let inner = w - 2. * pad;
    let followed = s.lib.favorites.contains(&x.id);
    let mut header = row()
        .w(inner)
        .center_y()
        .gap(7.)
        .child(line(&x.title, 19., 660., t["foreground"], inner - 86.))
        .child(space())
        .child(btn(
            t,
            "star",
            if followed { &SAVED } else { &SAVE },
            "追剧",
            |s, _| s.toggle(&s.player.id.clone()),
        ));
    if narrow {
        header = header.child(btn(t, "collapse", &CROSS, "收起选集", |s, _| {
            s.player.folded = true
        }))
    }
    let mut contents = col().w(inner).gap(16.);
    let mut tabs = row().gap(7.);
    tabs = tabs
        .child(chip(t, "list-tab", "选集", !s.expanded, |s, _| {
            s.expanded = false
        }))
        .child(chip(t, "info-tab", "简介", s.expanded, |s, _| {
            s.expanded = true
        }))
        .child(space())
        .child(hint(
            t,
            if x.total as usize > x.episodes.len() {
                format!("列出 {} / {} 集", x.episodes.len(), x.total)
            } else {
                format!("全 {} 集", x.total)
            },
        ))
        .w(inner)
        .center_y();
    contents = contents.child(tabs).child(rule(t));
    if s.expanded {
        let info = if x.intro.is_empty() {
            "暂无简介"
        } else {
            &x.intro
        };
        contents = contents.child(label(info, 14., 450., t["foreground"]).w(inner).wrap());
        for idx in episodes::range(x.episodes.len(), s.block) {
            let e = &x.episodes[idx];
            let key = x.id.clone();
            contents = contents.child(role(
                line(
                    format!("{}   {}", e.number(idx), e.title),
                    13.,
                    480.,
                    t["muted-foreground"],
                    inner,
                ),
                t,
                format!("episode-label{idx}"),
                &e.title,
                move |s, _| s.play(&key, idx, 0.),
            ))
        }
    } else {
        contents = contents.child(episodes::grid(s, t, x, inner, if narrow { 6 } else { 5 }));
    }
    let bottom = row()
        .w(inner)
        .center_y()
        .child(chip(
            t,
            "continues",
            if s.settings().auto_next {
                "自动连播  开"
            } else {
                "自动连播  关"
            },
            s.settings().auto_next,
            |s, _| s.toggle_auto_next(),
        ))
        .child(space())
        .child(btn(t, "help", &KEYS, "快捷键", |s, _| {
            s.player.menu(Panel::Keys)
        }))
        .child(btn(t, "options", &GEAR, "视频解码", |s, _| {
            s.player.menu(Panel::Decoder)
        }));
    let mut b = col()
        .size(w, h)
        .px(pad)
        .py(if narrow { 9. } else { 21. })
        .gap(if narrow { 8. } else { 15. })
        .fill(t["sidebar"]);
    if h > 270. {
        b = b.child(header)
    }
    b = b.child(
        col()
            .key("ep-scroll")
            .w(inner)
            .grow(1.)
            .shrink()
            .scroll(ScrollSpec::default())
            .child(contents),
    );
    if h > 220. {
        b = b.child(rule(t)).child(bottom)
    }
    b
}
fn overlay(mut video: El, s: &S, t: T) -> El {
    let p = &s.player;
    let cfg = s.settings();
    if !cfg.comments || p.clock.ended || p.clock.failed.is_some() {
        return video;
    }
    let text = |value: &str| label(value, 18., 580., t["media-text"].alpha(cfg.opacity));
    for line in &p.danmaku.visible {
        let c = &p.danmaku.items[line.index];
        let mut chip = row()
            .key(format!("comment-{}", line.index))
            .absolute(0., 0.)
            .live_offset(&line.offset)
            .h(27.)
            .px(8.)
            .center()
            .radius(5.)
            .fill(t["media-chip"]);
        let mut start = 0;
        for (range, img) in &c.stickers {
            if start < range.start {
                chip = chip.child(text(&c.text[start..range.start]));
            }
            chip = chip.child(
                el().size(STICKER_SIZE, STICKER_SIZE)
                    .pixels_fit(img.pixels(), SurfaceFit::Fit)
                    .opacity(cfg.opacity),
            );
            start = range.end;
        }
        if start < c.text.len() {
            chip = chip.child(text(&c.text[start..]));
        }
        video = video.child(chip);
    }
    video
}
pub fn view(s: &S, t: T, width: f32, height: f32, double_click_interval: f64) -> El {
    let p = &s.player;
    let c = &p.clock;
    let Some(x) = s.lib.shows.get(&p.id) else {
        return el();
    };
    let narrow = width <= 760.;
    let show = !p.folded && !s.full.get();
    let side = if !narrow && show {
        (width * 0.26).clamp(282., 360.)
    } else {
        0.
    };
    let below = if narrow && show {
        (height * 0.42).min(310.)
    } else {
        0.
    };
    let w = width - side;
    let h = height - below;
    let mut body = el()
        .size(w, h)
        .key("stage")
        .fill(t["player-bg"])
        .clip_rounded(0.)
        .on_pointer_move_local(|s: &mut S, _, _| s.player.show());
    if let Some(worker) = &p.worker
        && worker.output == VideoOutput::Embed
    {
        let fit = if s.settings().fill {
            SurfaceFit::Fill
        } else {
            SurfaceFit::Fit
        };
        let (vw, vh) = c.size;
        let display = el()
            .absolute(0., 0.)
            .size(w, h)
            .key(format!("surface-{}-{vw}-{vh}", c.id))
            .native_surface(&worker.screen, fit)
            .on_layout_tx(move |s: &mut S, [_, _, w, h], tx| {
                s.player.danmaku.resize(w, h);
                tx.request_poll();
                let scale = tx.scale();
                let (x, y) = if vw > 0 && vh > 0 {
                    let ratio = (w / vw as f32).min(h / vh as f32);
                    (vw as f32 * ratio, vh as f32 * ratio)
                } else {
                    (w, h)
                };
                s.player.resize(x, y, scale);
            });
        body = body.child(display);
    }
    let detached = p.detached();
    if !detached {
        body = overlay(body, s, t)
    }
    let gestures = el()
        .key(format!("stage-input-{}", c.id))
        .absolute(0., 0.)
        .size(w, h)
        .on_background_press(|s: &mut S, tx: &mut Tx| {
            s.player.show();
            if tx.press_clicks() == 0 {
                s.toggle_play();
            }
        })
        .on_gesture_arena(
            move |arena| {
                arena.add(TapRecognizer::exclusive());
                arena.add(
                    DoubleTapRecognizer::new()
                        .with_interval(double_click_interval)
                        .with_multi_tap_slop(4.),
                );
            },
            |s: &mut S, event, tx| match event.output {
                RecognizerOutput::Tap { .. } => s.toggle_play(),
                RecognizerOutput::DoubleTap { .. } => tx.toggle_full_screen(),
                _ => {}
            },
        );
    body = body.child(gestures);
    if c.ended || c.failed.is_some() || !c.loaded || detached {
        let msg = if c.ended {
            "本集已播完"
        } else if let Some(e) = &c.failed {
            e
        } else if p.resolving() {
            "正在检查本集片源…"
        } else if detached {
            "画面正在独立窗口中播放"
        } else {
            "正在打开视频…"
        };
        let mut status = col()
            .key("player-status")
            .absolute(0., 0.)
            .size(w, h)
            .center()
            .gap(13.)
            .child(label(clip(msg, 44), 15., 540., t["player-fg"]));
        if c.ended || c.failed.is_some() {
            let mut choices = row().gap(9.).child(button(
                t,
                "again",
                Some(&PLAY),
                if c.ended { "重新播放" } else { "重试" },
                true,
                |s, _| s.restart(s.options.window, false),
            ));
            if !x.has_catalogue() && c.failed.is_some() {
                let series = x.id.clone();
                let idx = p.index;
                let open = button(
                    t,
                    "official",
                    Some(&EXTERNAL),
                    "去红果播放",
                    true,
                    move |s, _| s.official_episode(&series, idx),
                );
                choices = if p.official_only {
                    row().gap(9.).child(open)
                } else {
                    choices.child(open)
                };
            }
            if x.next_episode(p.index).is_some() {
                choices = choices.child(button(
                    t,
                    "play-next",
                    Some(&NEXT),
                    "下一集",
                    false,
                    |s, _| s.step(1),
                ))
            }
            status = status.child(choices)
        }
        body = body.child(status);
    }
    if !p.hidden {
        body = body.child(controls::view(s, t, w, h, x))
    }
    if let Some(which) = p.panel {
        body = body.child(panel::view(s, t, w, h, which))
    }
    if let Some((msg, _)) = &s.alert {
        body = body.child(toast(t, msg, w, h - 129.));
    }
    let mut root = if narrow { col() } else { row() }
        .size(width, height)
        .fill(t["player-bg"])
        .child(body);
    if show {
        root = root.child(side_panel(
            s,
            theme::pair(t, true),
            if narrow { width } else { side },
            if narrow { below } else { height },
            x,
            narrow,
        ))
    }
    root
}
