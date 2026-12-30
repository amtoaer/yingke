use super::*;
use std::collections::HashSet;
use yingke_core::Person;

fn meta(s: &Show) -> String {
    if s.local() {
        return format!("本地片源  ·  {} 集", s.total);
    }
    if !s.tags.is_empty() {
        return s
            .tags
            .iter()
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
            .join(" · ");
    }
    if !s.metric.is_empty() {
        return s.metric.clone();
    }
    if s.total > 0 {
        format!("全 {} 集", s.total)
    } else {
        "红果短剧".into()
    }
}
fn progress_bar(s: &S, t: T, id: &str, w: f32) -> El {
    let ratio = s.lib.history.get(id).map_or(0., |p| p.fraction() as f32);
    el().size(w, 4.)
        .radius(2.)
        .fill(t["track"])
        .child(el().size(w * ratio, 4.).radius(2.).fill(t["progress"]))
}
fn poster(s: &S, t: T, x: &Show, w: f32, key: &str) -> El {
    let h = w / 0.706;
    let mut pic = image(s, t, &format!("{key}-art"), &x.cover, w, h, 10.).hover_scale(1.036);
    if x.total > 0 {
        let tag = format!("全 {} 集", x.total);
        pic = pic.child(
            row().absolute(0., 8.).w(w).pr(8.).justify_end().child(
                row()
                    .h(21.)
                    .px(7.)
                    .radius(5.)
                    .fill(t["media-chip"])
                    .center()
                    .child(label(tag, 11., 550., t["media-text"])),
            ),
        );
    }
    if x.local() && x.cover.is_empty() {
        pic = pic.child(col().w(w).absolute(0., h - 40.).px(9.).child(line(
            &x.title,
            13.,
            590.,
            t["muted-foreground"],
            w - 18.,
        )));
    }
    let id = x.id.clone();
    let mut card = col()
        .w(w)
        .gap(8.)
        .child(el().size(w, h).clip_rounded(10.).child(pic))
        .child(line(
            &x.title,
            if w < 120. { 13. } else { 15. },
            620.,
            t["foreground"],
            w,
        ))
        .child(line(meta(x), 12.5, 450., t["muted-foreground"], w));
    if s.lib.history.contains_key(&x.id) {
        card = card.child(progress_bar(s, t, &x.id, w));
    }
    role(card, t, key, &x.title, move |s, _| {
        s.go(R::Detail(id.clone()))
    })
}
fn grid(s: &S, t: T, l: &Layout, items: &[&Show], base: &str) -> El {
    let mut g = col().w(l.w).gap(25.);
    for (r, chunk) in items.chunks(l.cols).enumerate() {
        let mut lane = row().w(l.w).gap(l.gap);
        for (n, item) in chunk.iter().enumerate() {
            lane = lane.child(poster(
                s,
                t,
                item,
                l.unit(),
                &format!("{base}-{r}-{n}-{}", item.id),
            ))
        }
        g = g.child(lane)
    }
    g
}
fn fav(s: &S, t: T, x: &Show, key: &str) -> El {
    let id = x.id.clone();
    let saved = s.lib.favorites.contains(&id);
    button(
        t,
        key,
        Some(if saved { &SAVED } else { &SAVE }),
        if saved { "已追剧" } else { "追剧" },
        false,
        move |s, _| s.toggle(&id),
    )
}
fn launch(s: &S, t: T, x: &Show, k: &str) -> El {
    let id = x.id.clone();
    let linked = s.bound(&id);
    let native = x.local() || linked.is_some() || !s.options.offline;
    let resume = if native {
        s.lib.history.get(&linked.unwrap_or(x).id)
    } else {
        None
    };
    let title = if !native {
        "离线".into()
    } else if let Some(p) = resume.filter(|_| s.settings().resume) {
        let current = linked.unwrap_or(x);
        if !current.episodes.is_empty() {
            match p.resume_target(current) {
                None => "选择分集".into(),
                Some((0, _)) if p.completed => "重新播放".into(),
                Some((idx, _)) => format!("续看第 {} 集", current.episodes[idx].number(idx)),
            }
        } else if p.completed && p.index + 1 >= current.total as usize {
            "重新播放".into()
        } else {
            format!("续看第 {} 集", p.index + 1 + usize::from(p.completed))
        }
    } else {
        "立即播放".into()
    };
    button(
        t,
        k,
        Some(if native { &PLAY } else { &EXTERNAL }),
        &title,
        true,
        move |s, _| s.resume(&id),
    )
}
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
fn rank_card(s: &S, t: T, x: &Show, n: usize, w: f32, k: &str) -> El {
    let id = x.id.clone();
    let mut content = col()
        .w((w - 128.).max(92.))
        .gap(7.)
        .child(line(&x.title, 15., 620., t["foreground"], w - 128.))
        .child(line(meta(x), 13., 430., t["muted-foreground"], w - 128.));
    if !x.metric.is_empty() && x.metric != meta(x) {
        content = content.child(label(&x.metric, 12., 550., t["success"]));
    }
    let b = row()
        .size(w, 105.)
        .center_y()
        .gap(12.)
        .radius(9.)
        .hover(t["muted"])
        .px(6.)
        .child(
            label(
                format!("{n:02}"),
                16.,
                660.,
                if n <= 3 {
                    t["top-rank"]
                } else {
                    t["muted-foreground"]
                },
            )
            .w(25.),
        )
        .child(image(s, t, &format!("{k}-art"), &x.cover, 61., 86., 7.))
        .child(content);
    role(b, t, k, &x.title, move |s, _| s.go(R::Detail(id.clone())))
}
fn home(s: &S, t: T, l: &Layout) -> El {
    let group = s.page.items.iter().collect::<Vec<_>>();
    let mut main = col().w(l.w).gap(31.);
    if !s.page.banners.is_empty() || s.loading {
        main = main.child(hero(s, t, l));
    }
    if group.is_empty() {
        return main.child(empty(
            s,
            t,
            l,
            "推荐暂时不可用",
            "可以在本地片库打开视频或片单",
        ));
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
        .copied()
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
fn empty(s: &S, t: T, l: &Layout, title: &str, msg: &str) -> El {
    col()
        .w(l.w)
        .h((l.h - 118.).clamp(195., 448.))
        .center()
        .gap(14.)
        .child(icon(&OPEN, 31.).color(t["muted-foreground"]))
        .child(sub(
            t,
            if s.loading {
                "正在获取内容…"
            } else {
                title
            },
        ))
        .child(hint(t, msg))
        .child(button(
            t,
            "use-local",
            Some(&OPEN),
            "打开视频或片单",
            true,
            |s, tx| s.select(tx, false, None),
        ))
}
fn pagination(s: &S, t: T) -> El {
    let n = s.route.page();
    let mut line = row().w_full().gap(12.).center();
    if n > 1 {
        line = line.child(button(
            t,
            "prev-page",
            Some(&LEFT),
            "上一页",
            false,
            move |s, _| s.go(s.route.numbered(n - 1)),
        ))
    }
    if n > 1 || s.page.more {
        line = line.child(hint(t, format!("第 {n} 页")));
    }
    if s.page.more && n < 100 {
        line = line.child(button(
            t,
            "next-page",
            Some(&RIGHT),
            "下一页",
            false,
            move |s, _| s.go(s.route.numbered(n + 1)),
        ))
    }
    line
}
fn tags(l: &Layout, buttons: Vec<(usize, El)>) -> El {
    let mut out = col().w(l.w).gap(5.);
    let mut row_el = row().gap(5.);
    let mut used = 0.;
    for (count, b) in buttons {
        let occupied = count as f32 * 14. + 31.;
        if used + occupied > l.w {
            out = out.child(row_el);
            row_el = row().gap(5.);
            used = 0.;
        }
        used += occupied;
        row_el = row_el.child(b);
    }
    out.child(row_el)
}
fn categories(s: &S, t: T, l: &Layout, c: Category, g: &str) -> El {
    let mut tabs = row().w(l.w).center_y().gap(6.);
    for cat in Category::ALL {
        tabs = tabs.child(chip(t, cat.slug(), cat.name(), cat == c, move |s, _| {
            s.go(R::Library(cat, String::new(), 1))
        }))
    }
    if l.w > 500. {
        tabs = tabs.child(space()).child(chip(
            t,
            "sort",
            if s.sort {
                "集数优先"
            } else {
                "默认排序"
            },
            s.sort,
            |s, _| s.sort = !s.sort,
        ));
    }
    let mut top = col().w(l.w).gap(15.).child(tabs);
    if !s.page.genres.is_empty() {
        let mut buttons = vec![(
            2,
            chip(t, "all-genre", "全部", g.is_empty(), move |s, _| {
                s.go(R::Library(c, String::new(), 1))
            }),
        )];
        for (idx, (value, name)) in s.page.genres.iter().enumerate() {
            let v = value.clone();
            buttons.push((
                name.chars().count(),
                chip(t, format!("genre{idx}"), name, value == g, move |s, _| {
                    s.go(R::Library(c, v.clone(), 1))
                }),
            ));
        }
        top = top.child(tags(l, buttons));
    }
    top
}
fn charts(s: &S, t: T, l: &Layout, chart: Chart) -> El {
    let mut out = col().w(l.w).gap(15.);
    let buttons = s
        .options
        .source
        .charts()
        .iter()
        .copied()
        .map(|x| {
            (
                x.name().chars().count(),
                chip(t, x.slug(), x.name(), x == chart, move |s, _| {
                    s.go(R::Charts(x, 1))
                }),
            )
        })
        .collect();
    out = out.child(tags(l, buttons)).child(rule(t));
    let cols = if l.w > 1000. {
        3
    } else if l.w > 670. {
        2
    } else {
        1
    };
    let width = (l.w + l.gap) / cols as f32 - l.gap;
    for (r, items) in s.page.items.chunks(cols).enumerate() {
        let mut lane = row().w(l.w).gap(l.gap);
        for (i, x) in items.iter().enumerate() {
            lane = lane.child(rank_card(
                s,
                t,
                x,
                (s.route.page() as usize - 1) * 20 + r * cols + i + 1,
                width,
                &format!("rank{r}-{i}"),
            ));
        }
        out = out.child(lane)
    }
    out.child(pagination(s, t))
}
fn actor(s: &S, t: T, a: &Person, w: f32, key: &str) -> El {
    let id = a.id.clone();
    let d = w.min(90.) - 4.;
    let mut b = col()
        .w(w)
        .center()
        .gap(7.)
        .radius(9.)
        .py(8.)
        .hover(t["muted"])
        .child(image(
            s,
            t,
            &format!("{key}-photo"),
            &a.avatar,
            d,
            d,
            d / 2.,
        ))
        .child(
            label(&a.name, 14., 590., t["foreground"])
                .max_w(w)
                .max_lines(1)
                .ellipsis("…"),
        );
    if !a.role.is_empty() {
        b = b.child(hint(t, &a.role).max_w(w).max_lines(1).ellipsis("…"))
    }
    role(b, t, key, &a.name, move |s, _| {
        s.go(R::Actor(id.clone(), 1))
    })
}
fn actors(s: &S, t: T, l: &Layout, people: Vec<&Person>) -> El {
    let columns = (l.w / 113.).floor().max(3.) as usize;
    let mut out = col().w(l.w).gap(12.);
    for (r, chunk) in people.chunks(columns).enumerate() {
        let mut lane = row().w(l.w).gap(8.);
        for (i, a) in chunk.iter().enumerate() {
            lane = lane.child(actor(
                s,
                t,
                a,
                (l.w + 8.) / columns as f32 - 8.,
                &format!("who{r}-{i}"),
            ))
        }
        out = out.child(lane);
    }
    out
}
fn stars(s: &S, t: T, l: &Layout) -> El {
    let mut out = col().w(l.w).gap(22.);
    if s.options.source.has_catalogue()
        && let R::Stars(filter, _) = s.route
    {
        let mut tabs = row().gap(8.);
        for (i, g) in People::ALL.into_iter().enumerate() {
            tabs = tabs.child(chip(
                t,
                format!("people-{i}"),
                g.name(),
                g == filter,
                move |s, _| s.go(R::Stars(g, 1)),
            ))
        }
        out = out.child(tabs);
        if !s.page.actors.is_empty() {
            out = out.child(actors(s, t, l, s.page.actors.iter().collect()));
        } else if !s.loading && s.error.is_none() {
            out = out.child(empty(s, t, l, "暂无上榜演员", "可以切换筛选条件"));
        }
        return out.child(pagination(s, t));
    }
    let mut seen = HashSet::new();
    for (i, x) in s.page.items.iter().enumerate() {
        let people = x
            .people
            .iter()
            .filter(|a| seen.insert(a.id.clone()))
            .take(if l.narrow { 3 } else { 7 })
            .collect::<Vec<_>>();
        if people.is_empty() {
            continue;
        }
        let id = x.id.clone();
        out = out
            .child(role(
                row()
                    .gap(8.)
                    .center_y()
                    .child(label(&x.title, 17., 610., t["foreground"]))
                    .child(icon(&RIGHT, 16.).color(t["muted-foreground"])),
                t,
                format!("cast-link{i}"),
                "查看剧目",
                move |s, _| s.go(R::Detail(id.clone())),
            ))
            .child(actors(s, t, l, people))
            .child(rule(t));
    }
    if seen.is_empty() && !s.loading && s.error.is_none() {
        out = out.child(empty(
            s,
            t,
            l,
            "暂无演员资料",
            "可从剧集详情查看已收录的演员",
        ))
    }
    out
}
pub(super) fn episodes(s: &S, t: T, x: &Show, w: f32, cols: usize, watching: bool) -> El {
    let count = x.episodes.len();
    let mut list = col().w(w).gap(9.);
    let blocks = count.div_ceil(24);
    let block = s.block.min(blocks.saturating_sub(1));
    if blocks > 1 {
        let mut tabs = row().w(w).center_y().gap(3.);
        let left = block.saturating_sub(1).min(blocks.saturating_sub(3));
        if left > 0 {
            tabs = tabs.child(
                btn(t, "prev-b", &LEFT, "上一组", move |s, _| {
                    s.block = left - 1
                })
                .size(22., 28.),
            )
        }
        for i in left..(left + 3).min(blocks) {
            tabs = tabs.child(
                chip(
                    t,
                    format!("range{i}"),
                    &format!("{}–{}", x.episodes[i * 24].number(i * 24), {
                        let j = ((i + 1) * 24).min(count) - 1;
                        x.episodes[j].number(j)
                    }),
                    block == i,
                    move |s, _| s.block = i,
                )
                .px(7.),
            );
        }
        if left + 3 < blocks {
            tabs = tabs.child(
                btn(t, "next-b", &RIGHT, "下一组", move |s, _| {
                    s.block = left + 3
                })
                .size(22., 28.),
            )
        }
        list = list.child(tabs);
    }
    let cell = (w + 8.) / cols as f32 - 8.;
    let last = s.lib.history.get(&x.id).and_then(|p| p.locate(x));
    for start in (block * 24..(block * 24 + 24).min(count)).step_by(cols) {
        let mut lane = row().gap(8.);
        for idx in start..(start + cols).min(count).min(block * 24 + 24) {
            let id = x.id.clone();
            let now = if watching {
                s.player.index == idx
            } else {
                last == Some(idx)
            };
            let c = if now {
                t["primary-foreground"]
            } else if s.lib.progress_for(x, idx).is_some_and(|p| p.completed) {
                t["muted-foreground"]
            } else {
                t["foreground"]
            };
            let mut b = row()
                .size(cell, if watching { 37. } else { 40. })
                .center()
                .gap(4.)
                .radius(7.)
                .help(&x.episodes[idx].title);
            if now {
                b = b.fill(t["primary"]);
                if cell >= 41. {
                    b = b.child(icon(&PLAY, 10.).color(c))
                }
            } else {
                b = b.fill(t["muted"]).hover(t["selected"])
            }
            lane = lane.child(role(
                b.child(label(x.episodes[idx].number(idx).to_string(), 14., 550., c)),
                t,
                format!("episode{idx}"),
                &x.episodes[idx].title,
                move |s, _| {
                    let time = s
                        .lib
                        .progress_for(&s.lib.shows[&id], idx)
                        .filter(|p| s.settings().resume && !p.completed)
                        .map_or(0., |p| p.position);
                    if watching && s.player.index == idx {
                        s.seek(0.);
                        s.pause(false)
                    } else {
                        s.play(&id, idx, time)
                    }
                },
            ));
        }
        list = list.child(lane);
    }
    list
}
fn detail(s: &S, t: T, l: &Layout, id: &str) -> El {
    let Some(x) = s.lib.shows.get(id) else {
        return empty(s, t, l, "未找到剧集资料", "可以重试或打开本地片源");
    };
    let mut page = col().w(l.w).gap(22.);
    let small = l.w < 540.;
    let cw = if small {
        96.
    } else {
        (l.w * 0.23).clamp(155., 226.)
    };
    let gap = if small { 16. } else { 27. };
    let w = l.w - cw - gap;
    let mut panel = col()
        .w(w)
        .gap(if small { 10. } else { 15. })
        .child(
            label(
                &x.title,
                if small { 21. } else { 28. },
                680.,
                t["foreground"],
            )
            .w(w)
            .wrap()
            .max_lines(2),
        )
        .child(line(
            format!(
                "{}{}",
                meta(x),
                if !x.local() && x.total > 0 {
                    format!("    /    全 {} 集", x.total)
                } else {
                    String::new()
                }
            ),
            13.,
            480.,
            t["muted-foreground"],
            w,
        ));
    let info = || {
        label(&x.intro, 14., 450., t["foreground"])
            .font(TextStyle::new(14., 450.).lh(25.))
            .w(if small { l.w } else { w })
            .wrap()
            .max_lines(if s.expanded { 120 } else { 4 })
            .ellipsis("…")
    };
    if !small && !x.intro.is_empty() {
        panel = panel.child(info());
        if x.intro.chars().count() > (w / 14.) as usize * 4 {
            panel = panel.child(chip(
                t,
                "expand",
                if s.expanded { "收起" } else { "展开剧情" },
                false,
                |s, _| s.expanded = !s.expanded,
            ))
        }
    }
    let actions = row()
        .gap(10.)
        .child(launch(s, t, x, "play"))
        .child(fav(s, t, x, "save"));
    let header = if small { panel } else { panel.child(actions) };
    page = page.child(
        row()
            .gap(gap)
            .w(l.w)
            .child(image(
                s,
                t,
                &format!("cover-{id}"),
                &x.cover,
                cw,
                cw / 0.706,
                11.,
            ))
            .child(header),
    );
    if small {
        page = page.child(
            row()
                .gap(10.)
                .child(launch(s, t, x, "play"))
                .child(fav(s, t, x, "save")),
        );
        if !x.intro.is_empty() {
            page = page.child(info()).child(chip(
                t,
                "expand",
                if s.expanded { "收起" } else { "展开剧情" },
                false,
                |s, _| s.expanded = !s.expanded,
            ))
        }
    }
    if let Some(group) = &x.group {
        let mut seasons = s
            .lib
            .shows
            .values()
            .filter(|other| other.group.as_ref() == Some(group) && x.local() == other.local())
            .collect::<Vec<_>>();
        if seasons.len() > 1 {
            seasons.sort_by_cached_key(|s| (yingke_core::numeric(&s.title), s.title.clone()));
            let buttons = seasons
                .iter()
                .enumerate()
                .map(|(n, y)| {
                    let key = y.id.clone();
                    let title = clip(&y.title, 14);
                    (
                        title.chars().count(),
                        chip(t, format!("season{n}"), &title, y.id == id, move |s, _| {
                            s.go(R::Detail(key.clone()))
                        }),
                    )
                })
                .collect();
            page = page.child(sub(t, "同系列")).child(tags(l, buttons))
        }
    }
    if !x.people.is_empty() {
        let show_all = s.show_all;
        let more = x.people.len() > (l.w / 113.).floor().max(3.) as usize;
        let mut heading = row()
            .w(l.w)
            .center_y()
            .child(sub(t, "演职人员"))
            .child(space());
        if more {
            heading = heading.child(chip(
                t,
                "all-cast",
                if show_all { "收起" } else { "全部演员" },
                false,
                |s, _| s.show_all = !s.show_all,
            ))
        }
        page = page.child(
            col().gap(9.).child(heading).child(actors(
                s,
                t,
                l,
                x.people
                    .iter()
                    .take(if show_all {
                        60
                    } else {
                        (l.w / 113.).floor().max(3.) as usize
                    })
                    .collect(),
            )),
        )
    }
    page = page.child(rule(t));
    if x.local() && !x.episodes.is_empty() {
        let mut head = row()
            .w(l.w)
            .center_y()
            .gap(11.)
            .child(sub(t, "选集"))
            .child(hint(t, format!("全 {} 集", x.total)));
        if let Some(p) = s.lib.history.get(&x.id) {
            head = head.child(space()).child(hint(
                t,
                format!("上次看到第 {} 集 · {}", p.index + 1, timestamp(p.position)),
            ))
        }
        page = page.child(head).child(episodes(
            s,
            t,
            x,
            l.w,
            if l.cols == 6 {
                12
            } else if l.cols == 5 {
                8
            } else {
                6
            },
            false,
        ));
    } else if !x.local() {
        let note = if x.episodes.is_empty() {
            "暂未收到分集信息，可以刷新或关联片源。".to_string()
        } else if x.has_catalogue() {
            format!(
                "已收录 {} / {} 集，选择分集后获取播放地址。",
                x.episodes.len(),
                x.total
            )
        } else {
            format!(
                "官网列出 {} 集，选集后将检查本集能否在映刻播放。",
                x.episodes.len()
            )
        };
        let key = x.id.clone();
        let key2 = key.clone();
        let web = id.to_string();
        let mut controls = row().gap(10.);
        if !s.options.source.isolated() {
            controls = controls.child(button(
                t,
                "web",
                Some(&EXTERNAL),
                "红果官网",
                false,
                move |s, _| s.open_public(&web, &format!("/player/{web}")),
            ));
        }
        if let Some(local) = s.bound(id) {
            let local_id = local.id.clone();
            controls = controls.child(button(
                t,
                "binding",
                Some(&LIST),
                "本地选集",
                true,
                move |s, _| s.go(R::Detail(local_id.clone())),
            ));
        }
        controls = controls.child(button(
            t,
            "attach",
            Some(&OPEN),
            "关联片源",
            false,
            move |s, tx| s.select(tx, false, Some(key.clone())),
        ));
        if !small {
            controls = controls.child(button(
                t,
                "attach-dir",
                None,
                "关联系列目录",
                false,
                move |s, tx| s.select(tx, true, Some(key2.clone())),
            ))
        }
        let key3 = id.to_string();
        let mut heading = row().w(l.w).center_y().child(sub(t, "选集与片源"));
        if s.bound(id).is_some() {
            heading = heading.child(space()).child(chip(
                t,
                "detach",
                "解除关联",
                false,
                move |s, _| s.detach(&key3),
            ));
        }
        let mut section = col()
            .w(l.w)
            .gap(12.)
            .child(heading)
            .child(hint(t, note).w(l.w).wrap());
        if !x.episodes.is_empty() {
            section = section.child(episodes(s, t, x, l.w, if l.narrow { 6 } else { 12 }, false));
        }
        page = page.child(section.child(controls));
    }
    let mut related = s
        .lib
        .shows
        .values()
        .filter(|item| item.id != x.id && !item.local())
        .filter(|other| {
            other
                .people
                .iter()
                .any(|p| x.people.iter().any(|q| p.id == q.id))
                || other.tags.iter().any(|tag| x.tags.contains(tag))
        })
        .collect::<Vec<_>>();
    related.sort_by_key(|v| v.title.as_str());
    if !x.local() && !s.page.related.is_empty() {
        related = s
            .page
            .related
            .iter()
            .filter(|item| {
                !s.lib.shows.get(&item.id).is_some_and(|candidate| {
                    candidate.group.is_some() && candidate.group == x.group
                })
            })
            .collect();
    }
    related.truncate(l.cols);
    if !related.is_empty() {
        page = page
            .child(sub(t, "相关推荐"))
            .child(grid(s, t, l, &related, "related"))
    }
    page
}
fn history(s: &S, t: T, l: &Layout) -> El {
    let mut list = col().w(l.w).gap(13.);
    if s.delete_all {
        list = list.child(
            row()
                .w(l.w)
                .center_y()
                .gap(8.)
                .child(hint(t, "清空观看进度？"))
                .child(space())
                .child(chip(t, "no", "取消", false, |s, _| s.delete_all = false))
                .child(chip(t, "yes", "确认清空", true, |s, _| s.forget(None))),
        );
    }
    for (n, x) in s.list().iter().enumerate() {
        let id = x.id.clone();
        let id2 = id.clone();
        let p = &s.lib.history[&id];
        let w = (l.w - if l.narrow { 161. } else { 316. }).clamp(120., 440.);
        let status = if p.completed {
            "已看完".into()
        } else {
            format!("{} / {}", timestamp(p.position), timestamp(p.duration))
        };
        let details = col()
            .gap(11.)
            .w(w)
            .child(line(&x.title, 16., 630., t["foreground"], w))
            .child(hint(t, format!("第 {} 集  ·  {status}", p.index + 1)))
            .child(progress_bar(s, t, &id, w));
        let main = role(
            row()
                .center_y()
                .gap(16.)
                .child(image(
                    s,
                    t,
                    &format!("history-art{n}"),
                    &x.cover,
                    69.,
                    94.,
                    8.,
                ))
                .child(details),
            t,
            format!("h{n}"),
            "查看剧集",
            move |s, _| s.go(R::Detail(id.clone())),
        );
        let mut lane = row().w(l.w).center_y().gap(6.).child(main).child(space());
        if !l.narrow {
            lane = lane.child(launch(s, t, x, &format!("continue{n}")))
        } else {
            let source = x.id.clone();
            lane = lane.child(btn(
                t,
                format!("continue{n}"),
                &PLAY,
                "继续观看",
                move |s, _| s.resume(&source),
            ))
        }
        list = list
            .child(lane.child(btn(
                t,
                format!("forget{n}"),
                &CROSS,
                "删除观看记录",
                move |s, _| s.forget(Some(id2.clone())),
            )))
            .child(rule(t));
    }
    if s.lib.history.is_empty() {
        list = list.child(empty(
            s,
            t,
            l,
            "还没有观看记录",
            "在映刻播放后，可在这里继续观看",
        ))
    }
    list
}
fn gallery(s: &S, t: T, l: &Layout) -> El {
    let mut list = col().w(l.w).gap(21.);
    match &s.route {
        R::Library(c, g, _) => list = list.child(categories(s, t, l, *c, g)),
        R::Actor(..) => {
            if let Some(a) = &s.page.actor {
                let w = l.w - 110.;
                list = list.child(
                    row()
                        .w(l.w)
                        .gap(20.)
                        .center_y()
                        .child(image(s, t, "portrait", &a.avatar, 90., 90., 45.))
                        .child(
                            col()
                                .w(w)
                                .gap(9.)
                                .child(heading(t, &a.name))
                                .child(hint(t, clip(&a.role, 130)).w(w).wrap().max_lines(4)),
                        ),
                );
                if !s.page.actors.is_empty() {
                    list = list.child(sub(t, "合作演员")).child(actors(
                        s,
                        t,
                        l,
                        s.page
                            .actors
                            .iter()
                            .take(if l.narrow { 3 } else { 7 })
                            .collect(),
                    ));
                }
                list = list.child(sub(
                    t,
                    &format!(
                        "作品  {}",
                        s.page.actor_total.unwrap_or(s.page.items.len() as u32)
                    ),
                ));
            }
        }
        R::Local => {
            list = list
                .child(
                    row()
                        .gap(10.)
                        .child(button(
                            t,
                            "file",
                            Some(&OPEN),
                            "打开文件",
                            true,
                            |s, tx| s.select(tx, false, None),
                        ))
                        .child(button(t, "folder", None, "导入目录", false, |s, tx| {
                            s.select(tx, true, None)
                        })),
                )
                .child(
                    hint(t, "支持本地视频、分集目录和 M3U 片单。拖入窗口即可打开。")
                        .w(l.w)
                        .wrap(),
                )
        }
        R::Search(q, _) if !q.is_empty() => {
            let mut seen = HashSet::new();
            let mut matching = s
                .lib
                .shows
                .values()
                .flat_map(|x| &x.people)
                .filter(|p| p.name.contains(q) && seen.insert(&p.id))
                .collect::<Vec<_>>();
            matching.sort_by_key(|p| p.name.as_str());
            if !matching.is_empty() {
                list = list.child(actors(s, t, l, matching))
            }
            if s.error.is_some() {
                list = list.child(hint(t, "以下仅匹配已浏览剧目和本地片库"))
            }
        }
        _ => {}
    }
    let items = s.list();
    if items.is_empty() {
        let (title, msg) = match s.route {
            R::Saved => ("还没有追剧", "在发现页或剧集详情点击追剧"),
            R::Local => ("本地片库为空", "打开视频后会自动加入片库"),
            R::Search(..) if s.error.is_some() => {
                ("本地没有匹配内容", "网络恢复后可以重试在线搜索")
            }
            R::Search(..) => ("没有找到匹配的内容", "尝试其他剧名、题材或演员"),
            _ => ("暂时没有内容", "请稍后重试"),
        };
        list = list.child(empty(s, t, l, title, msg));
    } else {
        list = list
            .child(grid(s, t, l, &items, "grid"))
            .child(pagination(s, t))
    }
    list
}
pub fn body(s: &S, t: T, l: &Layout) -> El {
    let mut b = col().w(l.w).gap(19.);
    let title = match &s.route {
        R::Library(..) => "分类",
        R::Charts(..) => "短剧排行榜",
        R::Stars(..) if !s.options.source.has_catalogue() => "热播剧主演",
        R::Stars(..) => "剧星榜",
        R::Saved => "我的追剧",
        R::Local => "本地片库",
        R::History => "观看历史",
        R::Settings => "设置",
        R::Themes => "外观主题",
        R::Keys => "快捷键",
        R::Search(..) => "搜索结果",
        _ => "",
    };
    if !title.is_empty() {
        let mut header = row().w(l.w).center_y().gap(12.).child(heading(t, title));
        if let R::Search(q, _) = &s.route {
            header = header.child(line(
                format!("“{q}”"),
                15.,
                520.,
                t["muted-foreground"],
                l.w - 138.,
            ))
        }
        if s.route == R::History && !s.lib.history.is_empty() {
            header =
                header
                    .child(space())
                    .child(chip(t, "delete", "清空记录", false, |s, _| {
                        s.delete_all = true
                    }))
        }
        b = b.child(header);
    }
    if s.page.source == Feed::Catalogue
        && !s.loading
        && matches!(s.route, R::Detail(..) | R::Home | R::Search(..))
    {
        let label = match s.options.source {
            Source::App { .. } => "来源  ·  红果 App",
            _ => "来源  ·  已配置的剧集服务",
        };
        b = b.child(hint(t, label))
    }
    if let Some(e) = &s.error {
        b = b.child(
            row()
                .w(l.w)
                .px(13.)
                .py(9.)
                .gap(12.)
                .radius(9.)
                .fill(t["muted"])
                .center_y()
                .child(label(e, 13., 500., t["danger"]).w(l.w - 116.).wrap())
                .child(space())
                .child(chip(t, "retry", "重试", false, |s, _| s.reload(true))),
        )
    } else if s.loading && !matches!(s.route, R::Home) {
        b = b.child(hint(
            t,
            if s.options.source.isolated() {
                "正在获取剧集资料…"
            } else {
                "正在获取红果资料…"
            },
        ))
    }
    if !s.page.note.is_empty() {
        b = b.child(hint(t, &s.page.note).w(l.w).wrap())
    }
    b.child(match &s.route {
        R::Home => home(s, t, l),
        R::Charts(c, _) => charts(s, t, l, *c),
        R::Stars(..) => stars(s, t, l),
        R::History => history(s, t, l),
        R::Detail(id) => detail(s, t, l, id),
        R::Themes | R::Settings | R::Keys => preferences::page(s, t, l),
        _ => gallery(s, t, l),
    })
}
