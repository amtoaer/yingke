use super::{Layout, R, S, T, btn, chip, clip, hint, image, label, line, role, rule, space};
use crate::icons::{
    APPEARANCE, CHART, CROSS, EXPLORE, FULL, GEAR, GRID, HISTORY, KEYS, LEFT, LOGO, MOON, RESTORE,
    RIGHT, SAVE, SEARCH, SIDE, STARS, SUN,
};
use rune::{
    Cursor, El, Icon, Phase, ScrollSpec, Tx, col, el, icon, row, text_input, tok::TextStyle,
};
use yingke_core::ThemeMode;
use yingke_hongguo::{Category, Chart};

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
        .hover(t.accent)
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
                .child(label(title, 13., 560., t.foreground))
                .child(label(caption, 12., 420., t.muted_foreground)),
        );
    let key = item.id.clone();
    role(body, t, k, &item.title, move |s, _| s.resume(&key))
}
pub(super) fn side(s: &S, t: T, sw: f32, h: f32, top: f32) -> El {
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
                .fill(t.primary)
                .child(icon(&LOGO, 19.).color(t.primary_foreground)),
        );
    if !small {
        header = header.child(label("映刻", 20., 720., t.foreground))
    }
    let mut side = col().size(sw - 1., h).fill(t.sidebar).px(12.).child(role(
        header,
        t,
        "logo",
        "映刻首页",
        |s, _| s.go(R::Home),
    ));
    let mk = |name: &'static str, g: &'static Icon, to: R, active: bool| {
        let mut b = row()
            .w(nw)
            .h(39.)
            .center_y()
            .gap(12.)
            .radius(8.)
            .px(if small { 13. } else { 12. });
        if active {
            b = b.fill(t.selected)
        } else {
            b = b.hover(t.accent)
        }
        b = b.child(icon(g, 18.).color(t.foreground));
        if small {
            b = b.help(name)
        } else {
            b = b.child(label(
                name,
                14.,
                if active { 650. } else { 510. },
                t.foreground,
            ));
            if to == R::Saved && !s.lib.favorites.is_empty() {
                b = b
                    .child(space())
                    .child(hint(t, s.lib.favorites.len().to_string()))
            }
            if to == R::Themes {
                b = b
                    .child(space())
                    .child(el().size(13., 13.).radius(7.).fill(t.primary))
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
            .child(label(name, 12., 550., t.muted_foreground))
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
            "剧星榜",
            &STARS,
            R::Stars(1),
            matches!(s.route, R::Stars(..) | R::Actor(..)),
        ))
        .child(el().h(if small { 5. } else { 12. }));
    if !small {
        nav = nav.child(title("我的"))
    }
    nav = nav
        .child(mk("我的追剧", &SAVE, R::Saved, s.route == R::Saved))
        .child(mk("观看历史", &HISTORY, R::History, s.route == R::History));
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
        .child(el().w(1.).h(h).fill(t.border))
}
pub(super) fn clamp_sidebar_width(width: f32) -> f32 {
    width.clamp(180., 248.)
}
pub(super) fn divider(t: T, sw: f32, h: f32, base: f32) -> El {
    el().key("sidebar-divider")
        .absolute(sw - 5., 0.)
        .size(9., h)
        .cursor(Cursor::ResizeEw)
        .hover(t.primary.alpha(0.18))
        .on_drag(move |s: &mut S, d, tx| {
            if d.phase == Phase::Down {
                d.data = sw;
                return;
            }
            let width = clamp_sidebar_width((d.data + d.dx).round());
            if d.phase == Phase::Up {
                s.sidebar_drag = None;
                if !d.cancelled() && width != d.data {
                    s.lib.settings.sidebar_width_offset = width - base;
                    s.persist();
                }
            } else {
                s.sidebar_drag = Some(width);
            }
            tx.instant();
        })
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
            t.muted_foreground,
        )
        .color(t.foreground)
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
        .border(1., if s.search.focused { t.ring } else { t.border })
        .fill(t.sidebar)
        .child(icon(&SEARCH, 17.).color(t.muted_foreground))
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
                    .fill(t.primary)
                    .hover(t.primary.alpha(0.87))
                    .child(label("搜索", 13., 600., t.primary_foreground)),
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
                .border(1., t.border)
                .fill(t.surface)
                .child(label("Ctrl K", 11., 500., t.muted_foreground)),
        );
    }
    b
}
pub(super) fn topbar(s: &S, t: T, l: &Layout, width: f32, top: f32, pad: f32, query: f32) -> El {
    let small = l.narrow;
    let dark = l.dark;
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
            .child(el().w(1.).h(15.).fill(t.border))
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
                if dark { &SUN } else { &MOON },
                "切换明暗",
                move |s, _| {
                    s.set_theme_mode(if dark {
                        ThemeMode::Light
                    } else {
                        ThemeMode::Dark
                    })
                },
            ))
            .child(el().w(8.))
            .child(el().w(1.).h(15.).fill(t.border))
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
pub(super) fn recent_searches(s: &S, t: T, w: f32) -> El {
    let mut list = col()
        .w(w)
        .padding(9.)
        .gap(3.)
        .radius(11.)
        .fill(t.surface)
        .border(1., t.border);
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
                        .hover(t.muted)
                        .child(icon(&HISTORY, 15.).color(t.muted_foreground))
                        .child(line(v, 14., 480., t.foreground, w - 100.)),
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
