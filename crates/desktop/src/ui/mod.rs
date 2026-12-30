mod catalogue;
mod preferences;
mod watch;
use crate::{
    icons::*,
    sources::Source,
    state::{Route as R, State as S},
    theme::{self, Theme},
};
use rune::{
    Color, Cursor, Cx, El, Icon, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text, text_input,
    tok::TextStyle,
};
use yingke_core::{Show, timestamp};
use yingke_hongguo::{Category, Chart, Feed, People};

type T = &'static Theme;
fn label(s: impl AsRef<str>, n: f32, b: f32, c: Color) -> El {
    text(s.as_ref()).font(TextStyle::new(n, b)).color(c)
}
fn line(s: impl AsRef<str>, n: f32, b: f32, c: Color, w: f32) -> El {
    label(s, n, b, c).w(w.max(1.)).max_lines(1).ellipsis("…")
}
fn clip(s: &str, limit: usize) -> String {
    let end = s.char_indices().nth(limit).map(|v| v.0);
    if let Some(i) = end {
        format!("{}…", &s[..i])
    } else {
        s.into()
    }
}
fn space() -> El {
    el().grow(1.)
}
fn rule(t: T) -> El {
    el().h(1.).w_full().fill(t["border"])
}
fn role(
    e: El,
    t: T,
    key: impl Into<String>,
    help: &str,
    act: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    e.key(key.into())
        .role("button")
        .label(help)
        .cursor(Cursor::Pointer)
        .focus_ring(2., 2., t["focus"])
        .press_scale(0.98)
        .on_press(act)
}
fn btn(
    t: T,
    id: impl Into<String>,
    g: &'static Icon,
    help: &str,
    act: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    role(
        row()
            .size(34., 34.)
            .center()
            .radius(8.)
            .hover(t["accent"])
            .help(help)
            .child(icon(g, 18.).color(t["foreground"])),
        t,
        id,
        help,
        act,
    )
}
fn button(
    t: T,
    id: impl Into<String>,
    g: Option<&'static Icon>,
    name: &str,
    primary: bool,
    act: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let c = if primary {
        t["primary-foreground"]
    } else {
        t["foreground"]
    };
    let mut b = row().h(37.).gap(7.).center().px(14.).radius(8.);
    b = if primary {
        b.fill(t["primary"]).hover(t["primary"].alpha(0.87))
    } else {
        b.border(1., t["input"])
            .fill(t["surface"])
            .hover(t["muted"])
    };
    if let Some(g) = g {
        b = b.child(icon(g, 16.).color(c));
    }
    role(b.child(label(name, 14., 600., c)), t, id, name, act)
}
fn chip(
    t: T,
    id: impl Into<String>,
    name: &str,
    on: bool,
    act: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let b = row().h(33.).px(11.).center().radius(7.);
    let b = if on {
        b.fill(t["primary"])
    } else {
        b.hover(t["muted"])
    };
    role(
        b.child(label(
            name,
            13.,
            if on { 620. } else { 470. },
            if on {
                t["primary-foreground"]
            } else {
                t["muted-foreground"]
            },
        )),
        t,
        id,
        name,
        act,
    )
}
fn heading(t: T, s: &str) -> El {
    label(s, 24., 670., t["foreground"])
}
fn sub(t: T, s: &str) -> El {
    label(s, 19., 650., t["foreground"])
}
fn hint(t: T, s: impl AsRef<str>) -> El {
    label(s, 13., 440., t["muted-foreground"])
}
fn image(s: &S, t: T, k: &str, url: &str, w: f32, h: f32, r: f32) -> El {
    let mut part = el().size(w, h).radius(r).fill(t["muted"]);
    if let Some(img) = s.net.as_ref().and_then(|n| n.images.peek(url)) {
        part = part.pixels_fit(img.pixels(), SurfaceFit::Fill)
    } else {
        part = part
            .center()
            .child(icon(&LOGO, (w * 0.35).min(40.)).color(t["muted-foreground"].alpha(0.5)));
    }
    if url.is_empty() {
        return part;
    }
    let url = url.to_owned();
    // A refresh cancels old image work even when grid indices stay the same.
    part.key(format!("{k}-{}", s.generation))
        .on_visible(move |s: &mut S, yes, _| {
            if let Some(net) = &mut s.net {
                net.image(&url, yes)
            }
        })
}
fn mini(s: &S, t: T, id: &str, w: f32, k: &str) -> El {
    let Some(item) = s.lib.shows.get(id) else {
        return el();
    };
    let title = clip(&item.title, ((w - 67.) / 13.) as usize);
    let caption = s.lib.history.get(id).map_or_else(
        || "尚未观看".into(),
        |p| {
            if p.completed {
                format!("第 {} 集 · 已看完", p.index + 1)
            } else {
                format!("第 {} 集 · {:.0}%", p.index + 1, p.fraction() * 100.)
            }
        },
    );
    let body = row()
        .w(w)
        .h(57.)
        .center_y()
        .px(9.)
        .gap(10.)
        .radius(8.)
        .hover(t["accent"])
        .child(image(
            s,
            t,
            &format!("{k}.image"),
            &item.cover,
            33.,
            43.,
            5.,
        ))
        .child(
            col()
                .gap(5.)
                .child(label(title, 13., 560., t["sidebar-foreground"]))
                .child(label(caption, 12., 420., t["muted-foreground"])),
        );
    let key = item.id.clone();
    role(body, t, k, &item.title, move |s, _| s.resume(&key))
}
fn side(s: &S, t: T, sw: f32, h: f32, top: f32) -> El {
    let small = sw < 100.;
    let nw = sw - 24.;
    let mut header = row()
        .h(top)
        .center_y()
        .gap(11.)
        .px(if small { 6. } else { 9. })
        .child(
            el().size(32., 32.)
                .radius(9.)
                .center()
                .fill(t["primary"])
                .child(icon(&LOGO, 19.).color(t["primary-foreground"])),
        );
    if !small {
        header = header.child(label("映刻", 20., 720., t["sidebar-foreground"]))
    }
    let mut side = col()
        .size(sw - 1., h)
        .fill(t["sidebar"])
        .px(12.)
        .child(role(header, t, "logo", "映刻首页", |s, _| {
            s.go(R::Home)
        }));
    let mk = |name: &'static str, g: &'static Icon, to: R, active: bool| {
        let c = if active {
            t["selected-foreground"]
        } else {
            t["sidebar-foreground"]
        };
        let mut b = row()
            .w(nw)
            .h(39.)
            .center_y()
            .gap(12.)
            .radius(8.)
            .px(if small { 13. } else { 12. });
        if active {
            b = b.fill(t["selected"])
        } else {
            b = b.hover(t["accent"])
        }
        b = b.child(icon(g, 18.).color(c));
        if small {
            b = b.help(name)
        } else {
            b = b.child(label(name, 14., if active { 650. } else { 510. }, c));
            if to == R::Saved && !s.lib.favorites.is_empty() {
                b = b
                    .child(space())
                    .child(hint(t, s.lib.favorites.len().to_string()))
            }
            if to == R::Themes {
                b = b
                    .child(space())
                    .child(el().size(13., 13.).radius(7.).fill(t["primary"]))
            }
        }
        role(b, t, name, name, move |s, _| s.go(to.clone()))
    };
    let mut nav = col().w(nw).gap(3.).pt(7.).pb(12.);
    let title = |name: &str| {
        row()
            .h(28.)
            .px(11.)
            .center_y()
            .child(label(name, 12., 550., t["muted-foreground"]))
    };
    if !small {
        nav = nav.child(title("探索"))
    }
    nav = nav
        .child(mk("发现", &EXPLORE, R::Home, s.route == R::Home))
        .child(mk(
            "分类",
            &GRID,
            R::Library(Category::Real, String::new(), 1),
            matches!(s.route, R::Library(..)),
        ))
        .child(mk(
            "排行榜",
            &CHART,
            R::Charts(Chart::Hot, 1),
            matches!(s.route, R::Charts(..)),
        ))
        .child(mk(
            if s.options.source.has_catalogue() {
                "剧星榜"
            } else {
                "热播剧主演"
            },
            &STARS,
            R::Stars(People::All, 1),
            matches!(s.route, R::Stars(..) | R::Actor(..)),
        ))
        .child(el().h(if small { 5. } else { 12. }));
    if !small {
        nav = nav.child(title("我的"))
    }
    nav = nav
        .child(mk("我的追剧", &SAVE, R::Saved, s.route == R::Saved))
        .child(mk("观看历史", &HISTORY, R::History, s.route == R::History))
        .child(mk("本地片库", &OPEN, R::Local, s.route == R::Local));
    if !small && !s.lib.history.is_empty() {
        nav = nav
            .child(el().h(12.))
            .child(rule(t))
            .child(el().h(6.))
            .child(title("继续观看"));
        for (id, n) in s.lib.watched().iter().zip(0..3) {
            nav = nav.child(mini(s, t, id, nw, &format!("recent{n}")))
        }
    }
    side = side
        .child(
            col()
                .key("navigation")
                .w(nw)
                .grow(1.)
                .shrink()
                .scroll(ScrollSpec::default())
                .child(nav),
        )
        .child(rule(t))
        .child(el().h(8.))
        .child(mk("外观主题", &APPEARANCE, R::Themes, s.route == R::Themes))
        .child(mk(
            "设置",
            &GEAR,
            R::Settings,
            matches!(s.route, R::Settings | R::Keys),
        ))
        .child(el().h(12.));
    row()
        .size(sw, h)
        .child(side)
        .child(el().w(1.).h(h).fill(t["border"]))
}
fn submit_draft(s: &mut S, tx: &mut Tx) {
    let draft = s.search.text.clone();
    s.submit_search(&draft);
    tx.blur();
}
fn search_box(s: &S, t: T, width: f32) -> El {
    let input = text_input(&s.search, TextStyle::new(13.5, 460.))
        .key("search")
        .label("搜索短剧、演员、题材")
        .placeholder(
            if width > 270. {
                "搜索短剧、演员、题材"
            } else {
                "搜索短剧"
            },
            t["muted-foreground"],
        )
        .color(t["foreground"])
        .grow(1.)
        .shrink()
        .h(36.)
        .pt(8.)
        .on_edit(|s: &mut S| &mut s.search)
        .on_focus_change(|s: &mut S, yes, _| {
            if yes {
                s.update_recent_menu();
            }
        })
        .on_input_change(|s: &mut S, _| s.update_recent_menu())
        .on_submit(submit_draft);
    let mut b = row()
        .w(width)
        .h(39.)
        .center_y()
        .gap(8.)
        .pl(12.)
        .pr(5.)
        .radius(10.)
        .border(
            1.,
            if s.search.focused {
                t["ring"]
            } else {
                t["input"]
            },
        )
        .fill(t["sidebar"])
        .child(icon(&SEARCH, 17.).color(t["muted-foreground"]))
        .child(input);
    if !s.search.text.is_empty() {
        b = b.child(
            btn(t, "clear", &CROSS, "清空搜索", |s, tx| {
                s.search = rune::TextEdit::new("");
                s.update_recent_menu();
                tx.focus("search", true)
            })
            .size(24., 24.),
        );
        if !s.search.text.trim().is_empty() {
            b = b.child(role(
                row()
                    .h(29.)
                    .px(10.)
                    .center()
                    .radius(7.)
                    .fill(t["primary"])
                    .hover(t["primary"].alpha(0.87))
                    .child(label("搜索", 13., 600., t["primary-foreground"])),
                t,
                "submit",
                "搜索",
                submit_draft,
            ));
        }
    } else if width > 300. {
        b = b.child(
            row()
                .h(22.)
                .px(6.)
                .center()
                .radius(5.)
                .border(1., t["border"])
                .fill(t["surface"])
                .child(label("Ctrl K", 11., 500., t["muted-foreground"])),
        );
    }
    b
}
fn topbar(s: &S, t: T, width: f32, top: f32, pad: f32, query: f32, small: bool) -> El {
    let mut left =
        row()
            .center_y()
            .gap(2.)
            .child(btn(t, "side", &SIDE, "切换侧栏", move |s, _| {
                if small {
                    s.drawer = !s.drawer
                } else {
                    s.compact = !s.compact
                }
            }));
    if width > 520. {
        left = left
            .child(el().w(8.))
            .child(el().w(1.).h(15.).fill(t["border"]))
            .child(el().w(8.))
            .child(btn(t, "prev", &LEFT, "返回", |s, _| s.previous()))
            .child(btn(t, "next", &RIGHT, "前进", |s, _| s.next()));
    }
    let mut right = row().center_y().gap(3.);
    if width > 585. {
        right = right.child(btn(t, "keys", &KEYS, "快捷键", |s, _| s.go(R::Keys)));
    }
    if width > 520. {
        right = right
            .child(btn(
                t,
                "dark",
                if t.dark { &SUN } else { &MOON },
                "切换明暗",
                move |s, _| {
                    s.lib.settings.theme = theme::pair(t, !t.dark).id.clone();
                    s.lib.settings.follow_system = false;
                    s.persist()
                },
            ))
            .child(el().w(8.))
            .child(el().w(1.).h(15.).fill(t["border"]))
            .child(el().w(8.));
    }
    right = right.child(btn(
        t,
        "fullscreen",
        if s.full.get() { &RESTORE } else { &FULL },
        "全屏  F11",
        |_, tx| tx.toggle_full_screen(),
    ));
    row()
        .size(width, top)
        .center_y()
        .justify_between()
        .window_drag()
        .px((pad - 7.).max(6.))
        .child(left)
        .child(right)
        .child(search_box(s, t, query).absolute((width - query) / 2., (top - 39.) / 2.))
}
fn recent_searches(s: &S, t: T, w: f32) -> El {
    let mut list = col()
        .w(w)
        .padding(9.)
        .gap(3.)
        .radius(11.)
        .fill(t["popover"])
        .border(1., t["border"]);
    let header = row()
        .w_full()
        .px(8.)
        .h(31.)
        .center_y()
        .child(hint(t, "最近搜索"))
        .child(space())
        .child(chip(t, "clear-recent", "清空", false, |s, _| {
            s.forget_search(None)
        }));
    list = list.child(header);
    for (n, v) in s.lib.recent.iter().take(6).enumerate() {
        let a = v.clone();
        let b = v.clone();
        list = list.child(
            row()
                .w_full()
                .center_y()
                .child(role(
                    row()
                        .grow(1.)
                        .h(35.)
                        .px(8.)
                        .center_y()
                        .gap(10.)
                        .radius(6.)
                        .hover(t["muted"])
                        .child(icon(&HISTORY, 15.).color(t["muted-foreground"]))
                        .child(line(v, 14., 480., t["popover-foreground"], w - 100.)),
                    t,
                    format!("q{n}"),
                    v,
                    move |s, tx| {
                        s.submit_search(&a);
                        tx.blur()
                    },
                ))
                .child(
                    btn(t, format!("rm{n}"), &CROSS, "移除", move |s, _| {
                        s.forget_search(Some(&b))
                    })
                    .size(27., 27.),
                ),
        );
    }
    list
}
struct Layout {
    w: f32,
    h: f32,
    cols: usize,
    gap: f32,
    narrow: bool,
}
impl Layout {
    fn unit(&self) -> f32 {
        (self.w + self.gap) / self.cols as f32 - self.gap
    }
}
pub fn view(s: &S, cx: &mut Cx<S>) -> El {
    let (w, h) = cx.window_size();
    s.full.set(cx.is_full_screen());
    let t = theme::choose(s.settings(), cx.system_dark());
    let mut root = el()
        .size(w, h)
        .fill(t["background"])
        .on_drop_files(|s: &mut S, paths, _| {
            if let Some(p) = paths.first() {
                s.open(p, None, true)
            }
        });
    if s.route == R::Player {
        root = root.child(watch::view(s, t, w, h))
    } else {
        let narrow = w <= 760.;
        let sw = if narrow {
            0.
        } else if s.compact || w <= 900. {
            68.
        } else if w <= 1040. {
            180.
        } else if w <= 1220. {
            192.
        } else {
            218.
        };
        let top = if w > 1220. {
            70.
        } else if narrow {
            58.
        } else {
            64.
        };
        let avail = w - sw;
        let pad = if narrow {
            14.
        } else if w <= 1040. {
            22.
        } else if w <= 1220. {
            28.
        } else {
            35.
        };
        let query = (avail - if avail > 520. { 314. } else { 115. }).clamp(168., 456.);
        let mut layout = row().size(w, h);
        if sw > 0. {
            layout = layout.child(side(s, t, sw, h, top))
        }
        let l = Layout {
            w: (avail - 2. * pad).clamp(270., 1480.),
            h: h - top,
            cols: if w > 1220. {
                6
            } else if w > 1040. {
                5
            } else if w > 760. {
                4
            } else {
                3
            },
            gap: if narrow {
                11.
            } else if w <= 1220. {
                16.
            } else {
                19.
            },
            narrow,
        };
        let body = catalogue::body(s, t, &l);
        let scroll = col()
            .key(format!("body{}", s.generation))
            .size(avail, h - top)
            .scroll(ScrollSpec::default())
            .child(
                col()
                    .w(avail)
                    .px((avail - l.w) / 2.)
                    .pt(9.)
                    .pb(36.)
                    .child(body),
            );
        layout = layout.child(
            col()
                .size(avail, h)
                .child(topbar(s, t, avail, top, pad, query, narrow))
                .child(scroll),
        );
        root = root.child(layout);
        if s.recent_open {
            root = root
                .child(
                    el().key("dismiss-search")
                        .absolute(0., top)
                        .size(w, h - top)
                        .on_press(|s: &mut S, tx: &mut Tx| {
                            s.recent_open = false;
                            tx.blur()
                        }),
                )
                .child(recent_searches(s, t, query).absolute(sw + (avail - query) / 2., top - 4.))
        }
        if narrow && s.drawer {
            root = root
                .child(
                    el().key("scrim")
                        .absolute(0., 0.)
                        .size(w, h)
                        .fill(t["scrim"])
                        .on_press(|s: &mut S| s.drawer = false),
                )
                .child(side(s, t, 215., h, top).absolute(0., 0.))
        }
    }
    if let Some((msg, _)) = &s.alert {
        root = root.child(
            row().absolute(0., (h - 86.).max(10.)).w(w).center().child(
                row()
                    .px(18.)
                    .py(11.)
                    .radius(10.)
                    .fill(t["toast-bg"])
                    .child(label(
                        clip(msg, ((w - 50.) / 14.) as usize),
                        14.,
                        550.,
                        t["toast-text"],
                    )),
            ),
        );
    }
    root
}
