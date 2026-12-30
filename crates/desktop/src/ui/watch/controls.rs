use super::{initial_pip_size, toggle_pip};
use crate::{
    icons::{
        BACK_FIVE, COMMENT, CROSS, FORWARD_FIVE, FULL, GRID, INFO, LEFT, MINIMIZE, NEXT, PAUSE,
        PIP, PLAY, PREV, RESTORE, SIDE, SILENT, SOUND,
    },
    playback::Panel,
    theme::MEDIA,
    ui::{S, T, label, line, role, space},
};
use rune::{Cursor, Drag, El, Icon, Phase, Tx, col, el, icon, row};
use yingke_core::{Show, timestamp};

fn glyph(
    t: T,
    key: &str,
    g: &'static Icon,
    name: &str,
    act: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    role(
        row()
            .size(36., 36.)
            .radius(8.)
            .center()
            .hover(MEDIA.control)
            .help(name)
            .child(icon(g, 19.).color(MEDIA.text)),
        t,
        key,
        name,
        act,
    )
}
fn slider(s: &S, t: T, w: f32, time: bool) -> El {
    let p = &s.player;
    let max = if time { p.clock.duration } else { 100. };
    let current = if time {
        p.scrub.unwrap_or(p.clock.time)
    } else if s.settings().muted {
        0.
    } else {
        s.settings().volume
    };
    let frac = (current / max.max(0.01)).clamp(0., 1.) as f32;
    let x = (w - 10.) * frac + 5.;
    let thick = if time { 4. } else { 3. };
    let c = if time { t.primary } else { MEDIA.text };
    let r = if time { 6. } else { 5. };
    el().size(w, 25.)
        .key(if time { "seek" } else { "volume" })
        .role("slider")
        .label(if time { "播放进度" } else { "音量" })
        .focus_ring(1.5, 2., t.ring)
        .cursor(Cursor::Pointer)
        .range_value(current, 0., max.max(0.01))
        .range_step(5.)
        .on_set_value(move |s: &mut S, v, _| {
            if time {
                s.seek(v)
            } else {
                s.set_volume(v);
                s.persist()
            }
        })
        .on_drag(move |s: &mut S, d: &mut Drag, tx| {
            if max <= 0. {
                return;
            }
            s.player.show();
            if d.phase == Phase::Down {
                d.data = current as f32
            }
            let value = if d.cancelled() {
                d.data as f64
            } else {
                ((d.x - 5.) / (w - 10.)).clamp(0., 1.) as f64 * max
            };
            if time {
                if d.phase == Phase::Up {
                    s.player.scrub = None;
                    if !d.cancelled() {
                        s.seek(value)
                    }
                } else {
                    s.player.scrub = Some(value)
                }
            } else {
                s.set_volume(value);
                if d.phase == Phase::Up {
                    s.persist()
                }
            }
            tx.instant();
        })
        .child(
            el().absolute(0., 12.5 - thick / 2.)
                .size(w, thick)
                .radius(2.)
                .fill(MEDIA.track),
        )
        .child(
            el().absolute(0., 12.5 - thick / 2.)
                .size(x, thick)
                .radius(2.)
                .fill(c),
        )
        .child(
            el().absolute(x - r, 12.5 - r)
                .size(2. * r, 2. * r)
                .radius(r)
                .fill(c),
        )
}
fn play_pause(s: &S, t: T) -> El {
    glyph(
        t,
        "pause",
        if s.player.playing() { &PAUSE } else { &PLAY },
        "播放或暂停  空格",
        |s, _| s.toggle_play(),
    )
}

fn mute(s: &S, t: T) -> El {
    let cfg = s.settings();
    glyph(
        t,
        "mute",
        if cfg.muted || cfg.volume <= 0. {
            &SILENT
        } else {
            &SOUND
        },
        "静音  M",
        |s, _| s.mute(),
    )
}

fn time_label(s: &S) -> El {
    let p = &s.player;
    label(
        format!(
            "{} / {}",
            timestamp(p.scrub.unwrap_or(p.clock.time)),
            timestamp(p.clock.duration)
        ),
        12.5,
        510.,
        MEDIA.text,
    )
}

fn footer(s: &S, t: T, width: f32, x: f32, y: f32, tools: El) -> El {
    col()
        .key("controls")
        .absolute(x, y)
        .w(width)
        .gap(2.)
        .on_hover_change(|s: &mut S, yes, _| {
            s.player.over = yes;
            s.player.show()
        })
        .child(slider(s, t, width, true))
        .child(tools)
}

pub(super) fn pip(s: &S, t: T, w: f32, h: f32, can_minimize: bool) -> El {
    let bg = MEDIA.background;
    let pad = if w < 300. { 9. } else { 10. };
    let width = w - 2. * pad;
    let mut overlay = el().absolute(0., 0.).size(w, h);
    if h >= 132. {
        let mut top = row()
            .absolute(pad, pad)
            .w(width)
            .center_y()
            .gap(4.)
            .child(glyph(t, "restore-pip", &RESTORE, "返回主窗口  W", toggle_pip).fill(MEDIA.chip))
            .child(space());
        if can_minimize && width >= 128. {
            top = top.child(
                glyph(t, "minimize", &MINIMIZE, "最小化", |_, tx| tx.minimize()).fill(MEDIA.chip),
            );
        }
        if width >= 80. {
            top = top.child(
                glyph(t, "close-pip", &CROSS, "暂停并关闭小窗", |s, tx| {
                    if s.player.playing() {
                        s.pause(true);
                    }
                    tx.close_window();
                })
                .fill(MEDIA.chip),
            );
        }
        overlay = overlay.child(top);
    }

    let skip = width >= 3. * 36.;
    let side = (width - if skip { 3. * 36. } else { 36. }) / 2.;
    let mut left = row().w(side).center_y();
    if side >= 128. {
        left = left.child(time_label(s));
    } else if side >= 44. {
        left = left.child(label(
            timestamp(s.player.scrub.unwrap_or(s.player.clock.time)),
            12.,
            510.,
            MEDIA.text,
        ));
    }
    let mut tools = row().size(width, 36.).center_y().child(left);
    if skip {
        tools = tools.child(glyph(t, "back-five", &BACK_FIVE, "快退 5 秒", |s, _| {
            s.seek(s.player.clock.time - 5.)
        }));
    }
    tools = tools.child(play_pause(s, t));
    if skip {
        tools = tools.child(glyph(
            t,
            "forward-five",
            &FORWARD_FIVE,
            "快进 5 秒",
            |s, _| s.seek(s.player.clock.time + 5.),
        ));
    }
    tools = tools.child(space());
    if side >= 36. {
        tools = tools.child(mute(s, t));
    }
    let volume_width = side - 36. - 52. - 36.;
    if volume_width >= 46. {
        tools = tools.child(slider(s, t, volume_width.min(88.), false));
    }
    if volume_width >= 0. {
        tools = tools.child(role(
            row()
                .size(52., 36.)
                .radius(8.)
                .center()
                .hover(MEDIA.control)
                .help("切换倍速")
                .child(label(
                    format!("{}×", s.settings().speed),
                    13.,
                    580.,
                    MEDIA.text,
                )),
            t,
            "speed",
            "切换倍速",
            |s, _| {
                let next = super::SPEEDS
                    .into_iter()
                    .find(|&v| v > s.settings().speed)
                    .unwrap_or(super::SPEEDS[0]);
                s.speed(next);
            },
        ));
    }
    if side >= 2. * 36. {
        tools = tools.child(glyph(
            t,
            "full",
            &FULL,
            "全屏  F",
            crate::toggle_full_screen,
        ));
    }
    let shade = h.min(108.);
    overlay
        .child(
            el().absolute(0., h - shade)
                .size(w, shade)
                .gradient(bg.alpha(0.), bg.alpha(0.92)),
        )
        .child(footer(s, t, width, pad, h - 73., tools))
}

pub(super) fn view(s: &S, t: T, w: f32, h: f32, item: &Show) -> El {
    let p = &s.player;
    let c = &p.clock;
    let cfg = s.settings();
    let pad = if w >= 600. { 21. } else { 10. };
    let title = if item.total > 1 {
        format!("{}    第 {} 集", item.title, p.number)
    } else {
        item.title.clone()
    };
    let can_pop_out = s.pip.is_none() && initial_pip_size(s).is_some();
    let title_width = w - if can_pop_out { 246. } else { 205. };
    let mut top = row()
        .absolute(0., 0.)
        .size(w, 60.)
        .px(pad - 4.)
        .center_y()
        .gap(5.)
        .window_drag()
        .child(glyph(t, "back", &LEFT, "返回", |s, tx| {
            if s.full.get() {
                tx.set_full_screen(false)
            }
            s.previous()
        }))
        .child(line(title, 16., 620., MEDIA.text, title_width))
        .child(space());
    if s.pip.is_some() {
        top = top.child(glyph(t, "restore-pip", &RESTORE, "退出小窗  W", toggle_pip))
    } else if can_pop_out {
        top = top.child(glyph(t, "pip", &PIP, "小窗播放  W", toggle_pip))
    }
    if w > 415. && s.pip.is_none() {
        top = top.child(glyph(t, "comments", &COMMENT, "弹幕选项  D", |s, _| {
            s.player.menu(Panel::Comments)
        }))
    }
    top = top
        .child(glyph(t, "stats", &INFO, "播放信息  I", |s, _| {
            s.player.menu(Panel::Info)
        }))
        .child(glyph(t, "list", &SIDE, "切换选集面板", |s, _| {
            s.player.folded = !s.player.folded
        }));
    let mut tools = row()
        .size(w - 2. * pad, 36.)
        .center_y()
        .gap(if w < 580. { 1. } else { 5. });
    if w >= 450. {
        tools = tools.child(glyph(t, "prev", &PREV, "上一集  P", |s, _| s.step(-1)));
    }
    tools = tools
        .child(play_pause(s, t))
        .child(glyph(t, "next", &NEXT, "下一集  N", |s, _| s.step(1)))
        .child(time_label(s))
        .child(space());
    if w > 625. {
        let catalogue = item.has_catalogue();
        let res = if catalogue && p.quality > 0 {
            p.quality as _
        } else {
            c.size.0.min(c.size.1)
        };
        tools = tools.child(role(
            row()
                .h(33.)
                .px(9.)
                .radius(7.)
                .center()
                .hover(MEDIA.control)
                .child(label(
                    if res == 0 {
                        if catalogue {
                            "清晰度".into()
                        } else {
                            "解码".into()
                        }
                    } else {
                        format!("{res}P")
                    },
                    13.,
                    570.,
                    MEDIA.text,
                )),
            t,
            "decoder",
            if catalogue { "清晰度" } else { "解码器" },
            move |s, _| {
                s.player.menu(if catalogue {
                    Panel::Quality
                } else {
                    Panel::Decoder
                })
            },
        ))
    }
    tools = tools
        .child(role(
            row()
                .h(34.)
                .px(7.)
                .radius(7.)
                .center()
                .hover(MEDIA.control)
                .child(label(format!("{}×", cfg.speed), 14., 580., MEDIA.text)),
            t,
            "speed",
            "倍速",
            |s, _| s.player.menu(Panel::Speed),
        ))
        .child(mute(s, t));
    if w > 530. {
        tools = tools.child(slider(s, t, 79., false))
    }
    if w > 610. {
        tools = tools.child(glyph(t, "fit", &GRID, "适应或填满画面", |s, _| {
            s.lib.settings.fill = !s.settings().fill;
            s.persist();
            s.notify(if s.settings().fill {
                "填满画面"
            } else {
                "适应窗口"
            })
        }));
    }
    tools = tools.child(glyph(
        t,
        "full",
        if s.full.get() { &RESTORE } else { &FULL },
        "全屏  F",
        crate::toggle_full_screen,
    ));
    let foot = footer(s, t, w - 2. * pad, pad, h - 77., tools);
    let bg = MEDIA.background;
    el().absolute(0., 0.)
        .key("player-controls")
        .size(w, h)
        .child(
            el().absolute(0., 0.)
                .size(w, 100.)
                .gradient(bg.alpha(0.86), bg.alpha(0.)),
        )
        .child(
            el().absolute(0., h - 129.)
                .size(w, 129.)
                .gradient(bg.alpha(0.), bg.alpha(0.9)),
        )
        .child(top)
        .child(foot)
}
