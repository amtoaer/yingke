use super::{Layout, R, S, T, button, chip, hint, label, role, rule, space, sub};
use crate::icons::{APPEARANCE, KEYS, LOGO};
use rune::{Color, El, col, el, icon, row};
use yingke_core::{Settings, ThemeMode, ipc::Decoder};

pub(super) const HELP: [(&str, &str); 16] = [
    ("搜索短剧", "Ctrl K"),
    ("设置", "Ctrl ,"),
    ("全屏", "F11 / F"),
    ("播放或暂停", "空格 / K"),
    ("切换小窗播放", "W"),
    ("快退或快进 5 秒", "← / →"),
    ("调节音量", "↑ / ↓"),
    ("静音", "M"),
    ("上一集 / 下一集", "P / N"),
    ("回到开头", "Home / 0"),
    ("调节倍速", "[   ]"),
    ("显示或隐藏弹幕", "D"),
    ("播放信息", "I"),
    ("收起面板、退出全屏或返回", "Esc"),
    ("关闭窗口（有托盘时隐藏）", "Ctrl W"),
    ("退出映刻", "Ctrl Q"),
];
fn switch(t: T, name: &str, on: bool, toggle: impl Fn(&mut Settings) + 'static, w: f32) -> El {
    let inner = el()
        .size(36., 21.)
        .radius(11.)
        .fill(if on { t.primary } else { t.border })
        .child(
            el().absolute(if on { 17.5 } else { 2.5 }, 2.5)
                .size(16., 16.)
                .radius(8.)
                .fill(if on { t.primary_foreground } else { t.surface }),
        );
    let b = row()
        .size(w, 47.)
        .px(11.)
        .center_y()
        .radius(8.)
        .hover(t.muted)
        .child(label(name, 14., 520., t.foreground))
        .child(space())
        .child(inner);
    role(b, t, name, name, move |s, _| {
        toggle(&mut s.lib.settings);
        s.persist()
    })
}
fn choices(
    t: T,
    name: &'static str,
    w: f32,
    opts: &[(f32, &str)],
    value: f32,
    set: fn(&mut Settings, f32),
) -> El {
    let mut list = row().center_y().gap(4.);
    for &(n, label) in opts {
        list = list.child(chip(
            t,
            format!("{name}{n}"),
            label,
            (value - n).abs() < 0.01,
            move |s, _| {
                set(&mut s.lib.settings, n);
                s.persist()
            },
        ));
    }
    row()
        .size(w, 46.)
        .px(10.)
        .center_y()
        .child(label(name, 14., 480., t.foreground))
        .child(space())
        .child(list)
}
pub(super) fn decoder_choice(t: T, selected: Decoder, decoder: Decoder) -> El {
    chip(
        t,
        decoder.option(),
        decoder.label(),
        selected == decoder,
        move |s, _| s.set_decoder(decoder),
    )
}

fn tray_icons(t: T, selected: ThemeMode) -> El {
    let mut choices = row().gap(6.);
    for (mode, title) in [
        (ThemeMode::System, "跟随系统"),
        (ThemeMode::Light, "亮色"),
        (ThemeMode::Dark, "暗色"),
    ] {
        let active = mode == selected;
        let mut choice = row()
            .h(38.)
            .px(10.)
            .center_y()
            .gap(6.)
            .radius(8.)
            .fill(if active { t.selected } else { t.surface })
            .border(1., if active { t.primary } else { t.border })
            .hover_border(t.ring);
        if mode != ThemeMode::System {
            let (bg, fg) = if mode == ThemeMode::Light {
                (Color::WHITE, Color::BLACK)
            } else {
                (Color::BLACK, Color::WHITE)
            };
            choice = choice.child(
                el().size(22., 22.)
                    .center()
                    .radius(5.)
                    .fill(bg)
                    .child(icon(&LOGO, 16.).color(fg)),
            );
        }
        choices = choices.child(role(
            choice.child(label(
                title,
                13.,
                if active { 620. } else { 470. },
                t.foreground,
            )),
            t,
            format!("tray-{title}"),
            title,
            move |s, _| s.set_tray_icon_mode(mode),
        ));
    }
    choices
}

pub(super) fn page(s: &S, t: T, l: &Layout) -> El {
    if s.route == R::Keys {
        let mut keys = col().w(l.w).gap(7.);
        for (name, key) in HELP {
            keys = keys
                .child(
                    row()
                        .h(35.)
                        .w(l.w)
                        .center_y()
                        .child(label(name, 14., 480., t.foreground))
                        .child(space())
                        .child(
                            row()
                                .h(26.)
                                .px(10.)
                                .center()
                                .radius(6.)
                                .border(1., t.border)
                                .fill(t.sidebar)
                                .child(label(key, 13., 550., t.foreground)),
                        ),
                )
                .child(rule(t));
        }
        return keys;
    }
    let cfg = s.settings();
    let w = l.w.min(880.);
    let mut choices_hw = if w < 475. { col() } else { row() }.gap(5.);
    for d in Decoder::ALL {
        choices_hw = choices_hw.child(decoder_choice(t, cfg.decoder, d));
    }
    col()
        .w(w)
        .gap(14.)
        .child(
            row()
                .gap(8.)
                .child(button(
                    t,
                    "theme",
                    Some(&APPEARANCE),
                    "外观主题",
                    false,
                    |s, _| s.go(R::Themes),
                ))
                .child(button(
                    t,
                    "keys-page",
                    Some(&KEYS),
                    "快捷键",
                    false,
                    |s, _| s.go(R::Keys),
                )),
        )
        .child(el().h(5.))
        .child(sub(t, "托盘图标"))
        .child(tray_icons(t, cfg.tray_icon_mode))
        .child(
            hint(t, "跟随系统时，浅色模式用黑色图标，深色模式用白色图标。")
                .w(w)
                .wrap(),
        )
        .child(rule(t))
        .child(sub(t, "播放"))
        .child(
            col()
                .w(w)
                .child(switch(
                    t,
                    "自动播放同季下一集",
                    cfg.auto_next,
                    |v| v.auto_next = !v.auto_next,
                    w,
                ))
                .child(switch(
                    t,
                    "从上次观看位置继续",
                    cfg.resume,
                    |v| v.resume = !v.resume,
                    w,
                ))
                .child(switch(
                    t,
                    "裁切画面以填满窗口",
                    cfg.fill,
                    |v| v.fill = !v.fill,
                    w,
                )),
        )
        .child(rule(t))
        .child(sub(t, "视频解码"))
        .child(choices_hw)
        .child(
            hint(
                t,
                "实际使用的解码器、画面导入方式和丢帧数可在播放时按 I 查看。",
            )
            .w(w)
            .wrap(),
        )
        .child(rule(t))
        .child(sub(t, "弹幕"))
        .child(
            col()
                .w(w)
                .child(switch(
                    t,
                    "显示弹幕",
                    cfg.comments,
                    |v| v.comments = !v.comments,
                    w,
                ))
                .child(choices(
                    t,
                    "不透明度",
                    w,
                    &[(0.5, "50%"), (0.7, "70%"), (0.85, "85%"), (1., "100%")],
                    cfg.opacity,
                    |a, v| a.opacity = v,
                ))
                .child(choices(
                    t,
                    "显示行数",
                    w,
                    &[(3., "3 行"), (5., "5 行"), (8., "8 行")],
                    cfg.rows as f32,
                    |a, v| a.rows = v as usize,
                ))
                .child(choices(
                    t,
                    "移动速度",
                    w,
                    &[(0.75, "慢"), (1., "标准"), (1.5, "快")],
                    cfg.comment_speed,
                    |a, v| a.comment_speed = v,
                )),
        )
        .child(
            hint(t, "弹幕按集加载，具体内容取决于当前剧集来源。")
                .w(w)
                .wrap(),
        )
        .child(rule(t))
        .child(sub(t, "缓存"))
        .child(
            row()
                .w(w)
                .center_y()
                .child(hint(t, "封面、头像与目录快照"))
                .child(space())
                .child(button(t, "clean", None, "清理缓存", false, |s, _| {
                    s.clear_cache();
                })),
        )
        .child(rule(t))
        .child(sub(t, "内容来源"))
        .child(hint(t, "红果短剧").w(w).wrap())
        .child(hint(
            t,
            concat!(
                "映刻 ",
                env!("CARGO_PKG_VERSION"),
                "  ·  Rune  /  libmpv  ·  Linux x86_64"
            ),
        ))
}
