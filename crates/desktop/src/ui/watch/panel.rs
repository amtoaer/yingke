use crate::{
    icons::{COMMENT, CROSS},
    playback::Panel,
    theme::MEDIA,
    ui::{S, T, btn, button, chip, hint, label, preferences, space, sub},
};
use rune::{El, ScrollSpec, col, el, row};
use yingke_core::{
    Settings,
    ipc::{Decoder, VideoOutput},
};

pub(super) fn view(s: &S, t: T, w: f32, h: f32, which: Panel) -> El {
    let p = &s.player;
    let c = &p.clock;
    let cfg = s.settings();
    let bw = (w - 24.).min(330.);
    let small = (h - 32.).clamp(123., 430.);
    let (title, content) = match which {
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
                        .child(label(v, 13., 510., t.foreground)),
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
                        t.foreground,
                    )))
            }
            ("快捷键", content)
        }
        Panel::Decoder => {
            let mut choices = col().gap(4.);
            let selected = s.options.decoder.unwrap_or(cfg.decoder);
            for decoder in Decoder::ALL {
                choices =
                    choices.child(preferences::decoder_choice(t, selected, decoder).w(bw - 32.));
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
                            format!("本集弹幕  {} 条", p.danmaku.items.len())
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
            let toggle = |name: &'static str, enabled: bool, set: fn(&mut Settings, bool)| {
                chip(t, name, name, enabled, move |s, _| {
                    set(&mut s.lib.settings, !enabled);
                    s.persist()
                })
            };
            options = options
                .child(toggle("更高不透明度", cfg.opacity > 0.8, |v, on| {
                    v.opacity = if on { 1. } else { 0.6 }
                }))
                .child(toggle("加快弹幕", cfg.comment_speed > 1., |v, on| {
                    v.comment_speed = if on { 1.5 } else { 1. }
                }))
                .child(toggle("增加显示行数", cfg.rows > 5, |v, on| {
                    v.rows = if on { 8 } else { 5 }
                }));
            ("弹幕设置", options)
        }
    };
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
        .fill(MEDIA.scrim.alpha(0.44))
        .on_background_press(|s: &mut S| s.player.panel = None)
        .child(
            col()
                .absolute(w - bw - 12., (h - small) / 2.)
                .size(bw, small)
                .radius(13.)
                .padding(16.)
                .gap(13.)
                .fill(t.surface)
                .border(1., t.border)
                .child(header)
                .child(
                    col()
                        .key("player-menu")
                        .grow(1.)
                        .shrink()
                        .w(bw - 32.)
                        .scroll(ScrollSpec::default())
                        .child(content.pb(10.)),
                ),
        )
}
