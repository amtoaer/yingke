mod controls;
mod panel;

use super::{S, T, btn, button, chip, clip, episodes, hint, label, line, role, rule, space, toast};
use crate::{
    icons::{CROSS, EXTERNAL, GEAR, KEYS, NEXT, PLAY, SAVE, SAVED},
    playback::{Panel, STICKER_SIZE},
    theme::{self, MEDIA},
};
use rune::{
    Cursor, Cx, DoubleTapRecognizer, El, Phase, RecognizerOutput, ScrollSpec, SharedWindowSpec,
    SurfaceFit, TapRecognizer, Tx, WindowOptions, col, el, row,
};
use yingke_core::Show;

const MIN_PIP_EDGE: f32 = 160.;
const SPEEDS: [f64; 8] = [0.5, 0.75, 1., 1.25, 1.5, 1.75, 2., 3.];

fn side_panel(s: &S, t: T, w: f32, h: f32, x: &Show, narrow: bool) -> El {
    let pad = if narrow { 14. } else { 21. };
    let inner = w - 2. * pad;
    let followed = s.lib.favorites.contains(&x.id);
    let mut header = row()
        .w(inner)
        .center_y()
        .gap(7.)
        .child(line(&x.title, 19., 660., t.foreground, inner - 86.))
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
        contents = contents.child(label(info, 14., 450., t.foreground).w(inner).wrap());
        for idx in episodes::range(x.episodes.len(), s.block) {
            let e = &x.episodes[idx];
            let key = x.id.clone();
            contents = contents.child(role(
                line(
                    format!("{}   {}", e.number(idx), e.title),
                    13.,
                    480.,
                    t.muted_foreground,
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
        .fill(t.sidebar);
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
fn overlay(mut video: El, s: &S) -> El {
    let p = &s.player;
    let cfg = s.settings();
    if !cfg.comments || p.clock.ended || p.clock.failed.is_some() {
        return video;
    }
    let text = |value: &str| label(value, 18., 580., MEDIA.text.alpha(cfg.opacity));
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
            .fill(MEDIA.chip);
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

fn pip_size((w, h): (u32, u32), long_edge: f32) -> Option<(f32, f32)> {
    if w == 0 || h == 0 {
        return None;
    }
    let scale = long_edge / w.max(h) as f32;
    Some((
        (w as f32 * scale).round().max(1.),
        (h as f32 * scale).round().max(1.),
    ))
}

fn initial_pip_size(s: &S) -> Option<(f32, f32)> {
    s.player.embedded()?;
    pip_size(s.player.clock.size, 480.)
}

pub fn toggle_pip(s: &mut S, tx: &mut Tx) {
    if let Some(window) = &s.pip {
        tx.focus_window("main");
        window.close();
        s.restore_from_tray();
        return;
    }
    let (Some(size), Some(parent)) = (initial_pip_size(s), &s.main_window) else {
        return;
    };
    if s.full.get() {
        tx.set_full_screen(false);
    }
    s.player.panel = None;
    s.player.danmaku.hide();
    s.pip_hovered = false;
    let spec = SharedWindowSpec::new(crate::PIP_WINDOW, "映刻 · 小窗播放", size, pip_view)
        .options(
            WindowOptions::default()
                .borderless(true)
                .always_on_top(true)
                .transient_for(parent.clone()),
        )
        .min_size((0., 0.))
        .aspect_ratio(size)
        .poll(|s, now, tx| s.pip.is_some() && s.poll_player(now, tx))
        .on_key(crate::on_key)
        .on_open_failed(|s, _, _| s.notify("无法打开小窗"))
        .on_close(|s, _| {
            if s.pip.take().is_some() {
                s.player.over = false;
                s.player.show();
                s.load_comments(false);
            }
        });
    s.pip = Some(tx.open_shared_window(spec));
}

fn pip_view(s: &S, cx: &mut Cx<S>) -> El {
    let (w, h) = cx.window_size();
    let body = el()
        .size(w, h)
        .fill(MEDIA.background)
        .window_drag_only()
        .on_hover_change(|s: &mut S, inside, _| {
            s.pip_hovered = inside;
            if inside {
                s.player.show();
            }
        })
        .on_pointer_move_local(|s: &mut S, _, _| s.player.show())
        .on_secondary_press(|_: &mut S, _, tx| tx.close_window());
    let mut body = video(body, s, w, h, true);
    if s.pip_hovered && !s.player.hidden {
        let t = theme::palette(s.settings(), true);
        let can_minimize = cx.window_actions().minimize != Some(false);
        body = body.child(controls::pip(s, t, w, h, can_minimize));
    }
    let bands = |length: f32| {
        let edge = 8.0_f32.min(length / 3.);
        [
            (0., edge, -1),
            (edge, length - 2. * edge, 0),
            (length - edge, edge, 1),
        ]
    };
    for (x, width, sx) in bands(w) {
        for (y, height, sy) in bands(h) {
            let cursor = match (sx, sy) {
                (0, 0) => continue,
                (0, _) => Cursor::ResizeNs,
                (_, 0) => Cursor::ResizeEw,
                _ if sx == sy => Cursor::ResizeNwse,
                _ => Cursor::ResizeNesw,
            };
            let grip = el()
                .absolute(x, y)
                .size(width, height)
                .cursor(cursor)
                .on_drag(move |s: &mut S, d, tx| {
                    if d.phase == Phase::Down {
                        d.data = w.max(h);
                        return;
                    }
                    let (vw, vh) = s.player.clock.size;
                    if vw == 0 || vh == 0 {
                        return;
                    }
                    let length = if d.cancelled() {
                        d.data
                    } else {
                        let (vx, vy) = (sx as f32 * vw as f32, sy as f32 * vh as f32);
                        let delta = (d.dx * vx + d.dy * vy) / (vx * vx + vy * vy);
                        (d.data + delta * vw.max(vh) as f32).max(MIN_PIP_EDGE)
                    };
                    if let Some(size) = pip_size((vw, vh), length) {
                        tx.resize_window_instant(size);
                    }
                });
            body = body.child(grip);
        }
    }
    body
}

fn video(body: El, s: &S, w: f32, h: f32, pip: bool) -> El {
    let p = &s.player;
    let Some(worker) = p.embedded() else {
        return body;
    };
    let fit = if !pip && s.settings().fill {
        SurfaceFit::Fill
    } else {
        SurfaceFit::Fit
    };
    let (vw, vh) = p.clock.size;
    let display = el()
        .absolute(0., 0.)
        .size(w, h)
        .key(format!("surface-{}", worker.screen.id().get()))
        .native_surface(&worker.screen, fit);
    let mut layout = el()
        .absolute(0., 0.)
        .size(w, h)
        .key(format!("video-layout-{}-{vw}-{vh}", p.clock.id))
        .on_layout_tx(move |s: &mut S, [_, _, w, h], tx| {
            if !pip {
                s.player.danmaku.resize(w, h);
            }
            tx.request_poll();
            let scale = tx.scale();
            let (x, y) = if vw > 0 && vh > 0 {
                let ratio = (w / vw as f32).min(h / vh as f32);
                (vw as f32 * ratio, vh as f32 * ratio)
            } else {
                (w, h)
            };
            s.resize_video(x, y, scale);
        });
    if pip {
        layout = layout.on_mount_any(move |tx| {
            if let Some(size) = pip_size((vw, vh), w.max(h)) {
                tx.set_window_size_limits(pip_size((vw, vh), MIN_PIP_EDGE), None);
                tx.set_window_aspect_ratio(Some(size));
                if size != (w.round(), h.round()) {
                    tx.resize_window_instant(size);
                }
            }
        });
    }
    body.child(display).child(layout)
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
        .fill(MEDIA.background)
        .clip_rounded(0.)
        .on_pointer_move_local(|s: &mut S, _, _| s.player.show());
    let detached = p.detached();
    if s.pip.is_none() && !detached {
        body = overlay(video(body, s, w, h, false), s)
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
                RecognizerOutput::DoubleTap { .. } => crate::toggle_full_screen(s, tx),
                _ => {}
            },
        );
    body = body.child(gestures);
    let opening = !c.loaded && !p.embedded().is_some_and(|w| w.holding_frame());
    if c.ended || c.failed.is_some() || opening || detached || s.pip.is_some() {
        let msg = if c.ended {
            "本集已播完"
        } else if let Some(e) = &c.failed {
            e
        } else if p.resolving() {
            "正在检查本集片源…"
        } else if detached {
            "画面正在独立窗口中播放"
        } else if s.pip.is_some() {
            "正在小窗播放"
        } else {
            "正在打开视频…"
        };
        let mut status = col()
            .key("player-status")
            .absolute(0., 0.)
            .size(w, h)
            .center()
            .gap(13.)
            .child(label(clip(msg, 44), 15., 540., MEDIA.text));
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
        .fill(MEDIA.background)
        .child(body);
    if show {
        root = root.child(side_panel(
            s,
            theme::palette(s.settings(), true),
            if narrow { width } else { side },
            if narrow { below } else { height },
            x,
            narrow,
        ))
    }
    root
}

#[cfg(test)]
mod tests {
    use super::pip_size;

    #[test]
    fn pip_fits_the_long_edge_to_the_current_video() {
        assert_eq!(pip_size((0, 0), 480.), None);
        assert_eq!(pip_size((1280, 720), 480.), Some((480., 270.)));
        assert_eq!(pip_size((1080, 1920), 640.), Some((360., 640.)));
        assert_eq!(pip_size((720, 720), 320.), Some((320., 320.)));
    }
}
