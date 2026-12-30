use super::*;
use crate::playback::Panel;
use rune::{Drag, Phase};
use yingke_core::ipc::{Decoder, VideoOutput};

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
            .hover(t["player-control"])
            .help(name)
            .child(icon(g, 19.).color(t["player-fg"])),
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
    let c = if time {
        t["player-progress"]
    } else {
        t["player-fg"]
    };
    let r = if time { 6. } else { 5. };
    el().size(w, 25.)
        .key(if time { "seek" } else { "volume" })
        .role("slider")
        .label(if time { "播放进度" } else { "音量" })
        .focus_ring(1.5, 2., t["focus"])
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
                .fill(t["player-track"]),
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
fn controls(s: &S, t: T, w: f32, h: f32, item: &Show) -> El {
    let p = &s.player;
    let c = &p.clock;
    let cfg = s.settings();
    let pad = if w >= 600. { 21. } else { 10. };
    let title = if item.total > 1 {
        format!("{}    第 {} 集", item.title, p.number)
    } else {
        item.title.clone()
    };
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
        .child(line(title, 16., 620., t["player-fg"], w - 205.))
        .child(space());
    if w > 415. {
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
        .child(glyph(
            t,
            "pause",
            if p.playing() { &PAUSE } else { &PLAY },
            "播放或暂停  空格",
            |s, _| s.toggle_play(),
        ))
        .child(glyph(t, "next", &NEXT, "下一集  N", |s, _| s.step(1)))
        .child(label(
            format!(
                "{} / {}",
                timestamp(p.scrub.unwrap_or(c.time)),
                timestamp(c.duration)
            ),
            12.5,
            510.,
            t["player-fg"],
        ))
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
                .hover(t["player-control"])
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
                    t["player-fg"],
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
                .hover(t["player-control"])
                .child(label(format!("{}×", cfg.speed), 14., 580., t["player-fg"])),
            t,
            "speed",
            "倍速",
            |s, _| s.player.menu(Panel::Speed),
        ))
        .child(glyph(
            t,
            "mute",
            if cfg.muted || cfg.volume <= 0. {
                &SILENT
            } else {
                &SOUND
            },
            "静音  M",
            |s, _| s.mute(),
        ));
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
        |_, tx| tx.toggle_full_screen(),
    ));
    let foot = col()
        .key("controls")
        .absolute(pad, h - 77.)
        .w(w - 2. * pad)
        .gap(2.)
        .on_hover_change(|s: &mut S, yes, _| {
            s.player.over = yes;
            s.player.show()
        })
        .child(slider(s, t, w - 2. * pad, true))
        .child(tools);
    let bg = t["player-bg"];
    el().absolute(0., 0.)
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
fn panel(s: &S, t: T, w: f32, h: f32, which: Panel) -> El {
    let p = &s.player;
    let c = &p.clock;
    let cfg = s.settings();
    let bw = (w - 24.).min(330.);
    let small = (h - 32.).clamp(123., 430.);
    let (title, mut content) = match which {
        Panel::Info => {
            let rows = [
                ("视频尺寸", format!("{} × {}", c.size.0, c.size.1)),
                (
                    "实际解码",
                    if c.hwdec.is_empty() {
                        "软件 / 未报告".into()
                    } else {
                        c.hwdec.clone()
                    },
                ),
                ("像素格式", c.pixfmt.clone()),
                ("画面导入", p.path()),
                ("mpv 丢帧", c.dropped.to_string()),
                (
                    "已提交帧",
                    p.worker
                        .as_ref()
                        .map(|w| w.count.to_string())
                        .unwrap_or_default(),
                ),
                (
                    "音频时钟",
                    c.audio
                        .map(|n| format!("{n:.2} 秒"))
                        .unwrap_or_else(|| "无音轨".into()),
                ),
                (
                    "音画时钟差",
                    c.audio
                        .map(|a| format!("{:.0} ms", (c.time - a) * 1000.))
                        .unwrap_or_else(|| "—".into()),
                ),
            ];
            let mut content = col().w(bw - 32.).gap(11.);
            for (k, v) in rows {
                content = content.child(
                    row()
                        .w_full()
                        .center_y()
                        .child(hint(t, k))
                        .child(space())
                        .child(label(v, 13., 510., t["foreground"])),
                );
            }
            content = content.child(button(
                t,
                "switch",
                None,
                "切换视频窗口",
                false,
                |s, _| {
                    let embedded = s
                        .player
                        .worker
                        .as_ref()
                        .is_some_and(|w| w.output == VideoOutput::Embed);
                    s.restart(embedded, false)
                },
            ));
            ("播放信息", content)
        }
        Panel::Keys => {
            let mut content = col().w(bw - 32.).gap(9.);
            for (k, v) in preferences::HELP.iter().skip(3) {
                content =
                    content.child(row().w_full().child(hint(t, k)).child(space()).child(label(
                        v,
                        13.,
                        510.,
                        t["foreground"],
                    )))
            }
            ("快捷键", content)
        }
        Panel::Decoder => {
            let mut choices = col().gap(4.);
            for d in Decoder::ALL {
                choices = choices.child(
                    chip(
                        t,
                        d.option(),
                        d.label(),
                        s.options.decoder.unwrap_or(cfg.decoder) == d,
                        move |s, _| s.set_decoder(d),
                    )
                    .w(bw - 32.),
                )
            }
            ("视频解码", choices)
        }
        Panel::Quality => {
            let mut choices = col().gap(4.);
            for n in [0, 1080, 720, 540, 480, 360] {
                let name = if n == 0 {
                    "自动".into()
                } else {
                    format!("{n}P")
                };
                choices = choices.child(
                    chip(
                        t,
                        format!("resolution-{n}"),
                        &name,
                        cfg.quality == n,
                        move |s, _| s.set_quality(n),
                    )
                    .w(bw - 32.),
                )
            }
            ("优先清晰度", choices.child(hint(t, "实际清晰度以片源为准")))
        }
        Panel::Speed => {
            let mut choices = col().gap(4.);
            for n in [0.5, 0.75, 1., 1.25, 1.5, 1.75, 2., 3.] {
                choices = choices.child(
                    chip(
                        t,
                        format!("rate{n}"),
                        &format!("{n} ×"),
                        cfg.speed == n,
                        move |s, _| s.speed(n),
                    )
                    .w(bw - 32.),
                )
            }
            ("播放倍速", choices)
        }
        Panel::Comments => {
            let mut options = col()
                .gap(12.)
                .w(bw - 32.)
                .child(
                    hint(
                        t,
                        if p.comment_status.is_empty() {
                            format!("本集弹幕  {} 条", p.comments.len())
                        } else {
                            p.comment_status.clone()
                        },
                    )
                    .w(bw - 32.)
                    .wrap(),
                )
                .child(button(
                    t,
                    "toggle-d",
                    Some(&COMMENT),
                    if cfg.comments {
                        "关闭弹幕"
                    } else {
                        "开启弹幕"
                    },
                    false,
                    |s, _| s.danmaku(),
                ));
            if cfg.comments && s.lib.shows[&p.id].has_catalogue() {
                options = options.child(chip(
                    t,
                    "reload-comments",
                    "刷新在线弹幕",
                    false,
                    |s, _| s.load_comments(true),
                ));
            }
            for (name, enabled) in [
                ("更高不透明度", cfg.opacity > 0.8),
                ("加快弹幕", cfg.comment_speed > 1.),
                ("增加显示行数", cfg.rows > 5),
            ] {
                options = options.child(chip(t, name, name, enabled, move |s, _| {
                    let v = &mut s.lib.settings;
                    match name {
                        "更高不透明度" => v.opacity = if enabled { 0.6 } else { 1. },
                        "加快弹幕" => v.comment_speed = if enabled { 1. } else { 1.5 },
                        _ => v.rows = if enabled { 5 } else { 8 },
                    }
                    s.persist()
                }))
            }
            ("弹幕设置", options)
        }
    };
    content = content.pb(10.);
    let header = row()
        .w(bw - 32.)
        .h(36.)
        .center_y()
        .child(sub(t, title))
        .child(space())
        .child(btn(t, "pop-close", &CROSS, "关闭", |s, _| {
            s.player.panel = None
        }));
    el().absolute(0., 0.)
        .size(w, h)
        .key("cover-panel")
        .fill(t["scrim"])
        .on_background_press(|s: &mut S| s.player.panel = None)
        .child(
            col()
                .absolute(w - bw - 12., (h - small) / 2.)
                .size(bw, small)
                .radius(13.)
                .padding(16.)
                .gap(13.)
                .fill(t["popover"])
                .border(1., t["border"])
                .child(header)
                .child(
                    col()
                        .key("player-menu")
                        .grow(1.)
                        .shrink()
                        .w(bw - 32.)
                        .scroll(ScrollSpec::default())
                        .child(content),
                ),
        )
}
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
            "本地片源"
        } else {
            &x.intro
        };
        contents = contents.child(label(info, 14., 450., t["foreground"]).w(inner).wrap());
        for (idx, e) in x
            .episodes
            .iter()
            .enumerate()
            .skip(s.block * EPISODES_PER_BLOCK)
            .take(EPISODES_PER_BLOCK)
        {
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
        contents = contents.child(catalogue::episodes(
            s,
            t,
            x,
            inner,
            if narrow { 6 } else { 5 },
            true,
        ));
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
            |s, _| {
                s.lib.settings.auto_next = !s.settings().auto_next;
                s.persist()
            },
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
fn overlay(mut video: El, s: &S, t: T, w: f32, h: f32) -> El {
    let p = &s.player;
    let cfg = s.settings();
    if p.comments.is_empty() || !cfg.comments || p.clock.ended {
        return video;
    }
    let pos = p.clock.time
        + if p.playing() {
            p.clock_seen.elapsed().as_secs_f64().min(0.35) * cfg.speed
        } else {
            0.
        };
    let seconds = 8.0 / cfg.comment_speed as f64;
    let start = p.comments.partition_point(|c| c.at < pos - seconds);
    let tracks = cfg.rows.min(((h - 90.) / 31.).max(1.) as usize);
    let mut prior = [-10_000f32; 10];
    for (n, c) in p
        .comments
        .iter()
        .enumerate()
        .skip(start)
        .take_while(|(_, c)| c.at <= pos)
        .take(160)
    {
        let lane = n % tracks;
        let width = c.text.chars().count() as f32 * 19. + 22.;
        let x = w - ((pos - c.at) / seconds) as f32 * (w + width);
        if x < prior[lane] + 30. {
            continue;
        }
        prior[lane] = x + width;
        let y = if p.hidden { 20. } else { 62. } + lane as f32 * 31.;
        video = video.child(
            row()
                .absolute(x, y)
                .h(27.)
                .px(8.)
                .center()
                .radius(5.)
                .fill(t["media-chip"])
                .child(label(
                    &c.text,
                    18.,
                    580.,
                    t["media-text"].alpha(cfg.opacity),
                )),
        );
    }
    video
}
pub fn view(s: &S, t: T, width: f32, height: f32) -> El {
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
        .on_pointer_move_local(|s: &mut S, _, _| s.player.show())
        .on_background_press(|s: &mut S| {
            s.player.show();
            s.toggle_play()
        })
        .on_double_press(|_: &mut S, tx: &mut Tx| tx.toggle_full_screen());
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
    let detached = p
        .worker
        .as_ref()
        .is_some_and(|x| x.output == VideoOutput::Window);
    if !detached {
        body = overlay(body, s, t, w, h)
    }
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
            if !x.local()
                && !x.has_catalogue()
                && !s.options.source.isolated()
                && c.failed.is_some()
            {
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
        body = body.child(controls(s, t, w, h, x))
    }
    if let Some(which) = p.panel {
        body = body.child(panel(s, t, w, h, which))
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
