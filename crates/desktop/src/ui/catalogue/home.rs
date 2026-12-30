use super::{empty, grid, rank_card};
use crate::{
    icons::{LEFT, LOOP, PLAY, RIGHT, SAVE, SAVED},
    ui::{Layout, R, S, T, btn, chip, hint, image, label, line, role, space, sub},
};
use rune::{El, col, el, icon, row};
use yingke_hongguo::Chart;

fn hero(s: &S, t: T, l: &Layout) -> El {
    let w = l.w;
    let h = (w / 3.48).clamp(if l.narrow { 192. } else { 225. }, 412.);
    let count = s.page.banners.len();
    if count == 0 {
        return el()
            .size(w, h)
            .radius(15.)
            .fill(t["muted"])
            .center()
            .child(hint(t, "正在加载推荐…"));
    }
    let x = &s.page.banners[s.banner % count];
    let url = if !x.wide.is_empty() {
        &x.wide
    } else {
        &x.cover
    };
    let bg = image(s, t, &format!("feature-{}", x.id), url, w, h, 15.);
    let dark = t["media-scrim"];
    let mut hero = el()
        .size(w, h)
        .radius(15.)
        .clip_rounded(15.)
        .fill(dark)
        .child(bg)
        .child(
            el().absolute(0., 0.)
                .size(w, h)
                .radius(15.)
                .linear_gradient(
                    std::f32::consts::FRAC_PI_2,
                    [
                        (0., dark.alpha(0.91)),
                        (0.34, dark.alpha(0.66)),
                        (0.76, dark.alpha(0.02)),
                        (1., dark.alpha(0.07)),
                    ],
                ),
        );
    let pad = if l.narrow { 19. } else { (w * 0.045).min(54.) };
    let fg = t["media-text"];
    let xw = if l.narrow { w - 2. * pad } else { w * 0.45 };
    let size = if l.narrow {
        24.
    } else {
        (w / (x.title.chars().count() as f32 * 2.32).clamp(19., 30.)).clamp(25., 49.)
    };
    let title = label(&x.title, size, 720., fg)
        .w(xw)
        .wrap()
        .max_lines(2)
        .ellipsis("…");
    let mut actions = row().gap(10.).center_y();
    let id = x.id.clone();
    let id2 = id.clone();
    let watch = s.lib.favorites.contains(&id);
    let main = role(
        row()
            .h(39.)
            .px(17.)
            .gap(8.)
            .center()
            .radius(8.)
            .fill(t["media-action"])
            .child(icon(&PLAY, 15.).color(t["media-ink"]))
            .child(label("查看详情", 14., 640., t["media-ink"])),
        t,
        "hero-detail",
        &x.title,
        move |s, _| s.go(R::Detail(id.clone())),
    );
    actions = actions.child(main);
    if !l.narrow || w > 500. {
        actions = actions.child(role(
            row()
                .h(39.)
                .px(15.)
                .center()
                .gap(8.)
                .radius(8.)
                .fill(t["media-text"].alpha(0.22))
                .hover(t["media-text"].alpha(0.32))
                .child(icon(if watch { &SAVED } else { &SAVE }, 16.).color(fg))
                .child(label(if watch { "已追剧" } else { "追剧" }, 14., 560., fg)),
            t,
            "hero-save",
            "追剧",
            move |s, _| s.toggle(&id2),
        ))
    }
    let content = col()
        .absolute(pad, 0.)
        .size(xw, h)
        .justify_center()
        .gap(if l.narrow { 11. } else { 18. })
        .child(title)
        .child(line(
            x.tags
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join("   ·   "),
            14.,
            480.,
            t["media-dim"],
            xw,
        ))
        .child(actions);
    hero = hero.child(content);
    let mut dots = row()
        .absolute(0., h - 53.)
        .w(w)
        .h(34.)
        .pr(20.)
        .gap(7.)
        .center_y()
        .justify_end();
    if !l.narrow {
        for n in 0..count {
            dots = dots.child(role(
                el().size(if s.banner == n { 18. } else { 6. }, 6.)
                    .radius(3.)
                    .fill(fg.alpha(if s.banner == n { 1. } else { 0.58 })),
                t,
                format!("dot{n}"),
                "选择推荐",
                move |s, _| s.banner = n,
            ));
        }
        dots = dots.child(el().w(5.))
    }
    for (i, g) in [&LEFT, &RIGHT].into_iter().enumerate() {
        dots = dots.child(role(
            row()
                .size(32., 32.)
                .radius(16.)
                .fill(t["media-chip"])
                .hover(t["media-lower"])
                .center()
                .child(icon(g, 16.).color(fg)),
            t,
            format!("banner{i}"),
            if i == 0 { "上一部" } else { "下一部" },
            move |s, _| s.banner = (s.banner + if i == 0 { count - 1 } else { 1 }) % count,
        ))
    }
    hero.child(dots)
}

pub(super) fn view(s: &S, t: T, l: &Layout) -> El {
    let group = &s.page.items;
    let mut main = col().w(l.w).gap(31.);
    if !s.page.banners.is_empty() || s.loading {
        main = main.child(hero(s, t, l));
    }
    if group.is_empty() {
        return main.child(empty(s, t, l, "推荐暂时不可用", "请稍后重试或搜索剧名"));
    }
    let mut head = row()
        .w(l.w)
        .h(32.)
        .center_y()
        .child(sub(t, "正在热播"))
        .child(space());
    if group.len() > l.cols {
        head = head.child(btn(t, "batch", &LOOP, "换一批", |s, _| s.batch += 1))
    }
    head = head.child(chip(t, "all", "查看全部  〉", false, |s, _| {
        s.go(R::Charts(Chart::Hot, 1))
    }));
    let list = group
        .iter()
        .cycle()
        .skip((s.batch * l.cols) % group.len())
        .take(l.cols.min(group.len()))
        .collect::<Vec<_>>();
    main = main.child(
        col()
            .gap(14.)
            .child(head)
            .child(grid(s, t, l, &list, "popular")),
    );
    if s.page.sections.len() <= 1 {
        return main;
    }
    let mut section = col().w(l.w).gap(15.).child(sub(t, "短剧排行榜"));
    let cards = if l.narrow { 1 } else { 3 };
    let width = (l.w + l.gap) / (cards as f32) - l.gap;
    let mut strip = if l.narrow { col() } else { row() }.gap(l.gap);
    for (n, chart) in [Chart::Real, Chart::Comic, Chart::Ai]
        .into_iter()
        .enumerate()
    {
        let title = chart.name();
        let list = if let Some(rows) = s.page.sections.get(n + 1) {
            rows
        } else {
            continue;
        };
        let mut card = col()
            .w(width)
            .gap(6.)
            .radius(12.)
            .border(1., t["border"])
            .padding(13.)
            .child(role(
                row()
                    .w(width - 26.)
                    .h(31.)
                    .px(3.)
                    .center_y()
                    .child(label(title, 16., 650., t["foreground"]))
                    .child(space())
                    .child(icon(&RIGHT, 16.).color(t["muted-foreground"])),
                t,
                format!("chart-{n}"),
                title,
                move |s, _| s.go(R::Charts(chart, 1)),
            ));
        for (i, id) in list.iter().take(4).enumerate() {
            if let Some(x) = s.lib.shows.get(id) {
                card = card.child(rank_card(
                    s,
                    t,
                    x,
                    i + 1,
                    width - 26.,
                    &format!("hot{n}-{i}"),
                ))
            }
        }
        strip = strip.child(card);
    }
    section = section.child(strip);
    main.child(section)
}
