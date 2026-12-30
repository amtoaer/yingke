use super::*;
use yingke_core::{Settings, ipc::Decoder};

pub const HELP: [(&str, &str); 14] = [
    ("搜索短剧", "Ctrl K"),
    ("打开视频或片单", "Ctrl O"),
    ("设置", "Ctrl ,"),
    ("全屏", "F11 / F"),
    ("播放或暂停", "空格 / K"),
    ("快退或快进 5 秒", "← / →"),
    ("调节音量", "↑ / ↓"),
    ("静音", "M"),
    ("上一集 / 下一集", "P / N"),
    ("回到开头", "Home / 0"),
    ("调节倍速", "[   ]"),
    ("显示或隐藏弹幕", "D"),
    ("播放信息", "I"),
    ("收起面板、退出全屏或返回", "Esc"),
];
fn switch(t: T, name: &str, on: bool, toggle: impl Fn(&mut Settings) + 'static, w: f32) -> El {
    let inner = el()
        .size(36., 21.)
        .radius(11.)
        .fill(if on { t["primary"] } else { t["input"] })
        .child(
            el().absolute(if on { 17.5 } else { 2.5 }, 2.5)
                .size(16., 16.)
                .radius(8.)
                .fill(if on {
                    t["primary-foreground"]
                } else {
                    t["surface"]
                }),
        );
    let b = row()
        .size(w, 47.)
        .px(11.)
        .center_y()
        .radius(8.)
        .hover(t["muted"])
        .child(label(name, 14., 520., t["foreground"]))
        .child(space())
        .child(inner);
    role(b, t, name, name, move |s, _| {
        toggle(&mut s.lib.settings);
        s.persist()
    })
}
fn themes(s: &S, t: T, l: &Layout) -> El {
    let n = if l.w > 770. { 4 } else { 2 };
    let w = (l.w + l.gap) / n as f32 - l.gap;
    let mut out = col()
        .w(l.w)
        .gap(18.)
        .child(switch(
            t,
            "跟随系统明暗",
            s.settings().follow_system,
            |a| a.follow_system = !a.follow_system,
            l.w,
        ))
        .child(
            hint(t, "启用后，所选配色会随系统切换到对应的浅色或深色版本。")
                .w(l.w)
                .wrap(),
        );
    for chunk in theme::THEMES.chunks(n) {
        let mut lane = row().w(l.w).gap(l.gap);
        for a in chunk {
            let active = a.id == t.id;
            let pad = 10.;
            let width = w - 2. * pad;
            let mut side = col()
                .size(width * 0.25, 101.)
                .padding(7.)
                .gap(8.)
                .fill(a["sidebar"])
                .child(el().size(13., 13.).radius(4.).fill(a["primary"]));
            for i in 0..4 {
                side = side.child(
                    el().w_full()
                        .h(if i == 0 { 11. } else { 5. })
                        .radius(3.)
                        .fill(if i == 0 { a["selected"] } else { a["border"] }),
                )
            }
            let mut pics = row().gap(5.);
            for _ in 0..3 {
                pics = pics.child(
                    el().size(((width * 0.75 - 30.) / 3.).max(10.), 28.)
                        .radius(4.)
                        .fill(a["muted"]),
                )
            }
            let preview = row()
                .size(width, 101.)
                .border(1., a["border"])
                .radius(7.)
                .clip_rounded(7.)
                .fill(a["background"])
                .child(side)
                .child(
                    col()
                        .size(width * 0.75, 101.)
                        .padding(10.)
                        .gap(9.)
                        .child(el().w(width * 0.32).h(6.).radius(3.).fill(a["foreground"]))
                        .child(el().w(width * 0.56).h(4.).radius(2.).fill(a["border"]))
                        .child(el().size(39., 14.).radius(4.).fill(a["primary"]))
                        .child(pics),
                );
            let mut title = row()
                .w(width)
                .center_y()
                .child(label(&a.name, 14., 610., t["foreground"]))
                .child(space());
            if active {
                title = title.child(icon(&CHECK, 17.).color(t["success"]))
            }
            let b = col()
                .w(w)
                .padding(pad)
                .radius(12.)
                .gap(11.)
                .border(
                    if active { 2. } else { 1. },
                    if active { t["primary"] } else { t["border"] },
                )
                .hover_border(t["ring"])
                .child(preview)
                .child(title);
            lane = lane.child(role(b, t, &a.id, &a.name, move |s, _| {
                s.lib.settings.theme = a.id.clone();
                s.lib.settings.follow_system = false;
                s.persist()
            }))
        }
        out = out.child(lane)
    }
    out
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
        .child(label(name, 14., 480., t["foreground"]))
        .child(space())
        .child(list)
}
pub fn page(s: &S, t: T, l: &Layout) -> El {
    if s.route == R::Themes {
        return themes(s, t, l);
    }
    if s.route == R::Keys {
        let mut keys = col().w(l.w).gap(7.);
        for (name, key) in HELP {
            keys = keys
                .child(
                    row()
                        .h(35.)
                        .w(l.w)
                        .center_y()
                        .child(label(name, 14., 480., t["foreground"]))
                        .child(space())
                        .child(
                            row()
                                .h(26.)
                                .px(10.)
                                .center()
                                .radius(6.)
                                .border(1., t["input"])
                                .fill(t["sidebar"])
                                .child(label(key, 13., 550., t["foreground"])),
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
        choices_hw = choices_hw.child(chip(
            t,
            d.option(),
            d.label(),
            cfg.decoder == d,
            move |s, _| s.set_decoder(d),
        ));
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
            hint(
                t,
                match &s.options.source {
                    _ if s.options.offline => "离线时只读取本地视频同名的 .danmaku.json 文件。",
                    Source::Website => "本地视频读取同名 .danmaku.json 文件。官网公开内容没有在线弹幕。",
                    Source::App { .. } => "红果 App 按集获取弹幕。本地视频读取同名 .danmaku.json 文件。",
                    Source::Api { .. } => "剧集服务按集获取弹幕。本地视频读取同名 .danmaku.json 文件。",
                },
            )
            .w(w)
            .wrap(),
        )
        .child(rule(t))
        .child(sub(t, "本地数据"))
        .child(
            row()
                .w(w)
                .center_y()
                .child(hint(t, "封面、头像与目录快照"))
                .child(space())
                .child(button(t, "clean", None, "清理缓存", false, |s, _| {
                    s.pages.clear();
                    if let Some(net) = &mut s.net {
                        net.clear()
                    }
                })),
        )
        .child(rule(t))
        .child(sub(t, "内容来源"))
        .child(
            hint(
                t,
                match &s.options.source {
                    _ if s.options.offline => "离线模式 · 本地片库与当前来源已缓存的目录",
                    Source::Website => "红果官网 · 公开且可直接播放的集数可在应用内观看，其余集数请前往官方播放器。",
                    Source::App { only: true } => "仅红果 App · 与官网共用追剧和进度，目录缓存独立。",
                    Source::App { only: false } => "红果官网与 App · 搜索优先查官网，追剧和进度共用。",
                    Source::Api { only: true, .. } => "仅剧集服务 · 追剧和进度单独保存。",
                    Source::Api { only: false, .. } => "官网与剧集服务 · 搜索优先查官网，追剧和进度单独保存。",
                },
            )
            .w(w)
            .wrap(),
        )
        .child(hint(t, "映刻 0.2.0  ·  Rune  /  libmpv  ·  Linux x86_64"))
}
