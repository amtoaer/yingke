mod detail;
mod home;

use super::{
    Layout, R, S, T, btn, button, chip, clip, heading, hint, image, label, line, preferences, role,
    rule, space, sub, themes,
};
use crate::{
    icons::{CROSS, EXPLORE, PLAY, SAVE, SAVED},
    state::Tail,
    theme::{MEDIA, readable},
};
use rune::{El, IntersectionSpec, col, el, icon, row};
use std::borrow::Borrow;
use yingke_core::{Person, Show, timestamp};
use yingke_hongguo::{Category, Chart};

fn meta(s: &Show) -> String {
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
        .fill(t.border)
        .child(el().size(w * ratio, 4.).radius(2.).fill(t.primary))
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
                    .fill(MEDIA.chip)
                    .center()
                    .child(label(tag, 11., 550., MEDIA.text)),
            ),
        );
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
            t.foreground,
            w,
        ))
        .child(line(meta(x), 12.5, 450., t.muted_foreground, w));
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
    let title = if let Some(p) = s.lib.history.get(&id).filter(|_| s.settings().resume) {
        if !x.episodes.is_empty() {
            match p.resume_target(x) {
                None => "选择分集".into(),
                Some((0, _)) if p.completed => "重新播放".into(),
                Some((idx, _)) => format!("续看第 {} 集", x.episodes[idx].number(idx)),
            }
        } else if p.completed && p.index + 1 >= x.total as usize {
            "重新播放".into()
        } else {
            format!("续看第 {} 集", p.index + 1 + usize::from(p.completed))
        }
    } else {
        "立即播放".into()
    };
    button(t, k, Some(&PLAY), &title, true, move |s, _| s.resume(&id))
}
fn rank_card(s: &S, t: T, x: &Show, n: usize, w: f32, k: &str) -> El {
    let id = x.id.clone();
    let mut content = col()
        .w((w - 128.).max(92.))
        .gap(7.)
        .child(line(&x.title, 15., 620., t.foreground, w - 128.))
        .child(line(meta(x), 13., 430., t.muted_foreground, w - 128.));
    if !x.metric.is_empty() && x.metric != meta(x) {
        content = content.child(label(&x.metric, 12., 550., t.success));
    }
    let b = row()
        .size(w, 105.)
        .center_y()
        .gap(12.)
        .radius(9.)
        .hover(t.muted)
        .px(6.)
        .child(
            label(
                format!("{n:02}"),
                16.,
                660.,
                if n <= 3 {
                    readable(t.primary, t.background)
                } else {
                    t.muted_foreground
                },
            )
            .w(25.),
        )
        .child(image(s, t, &format!("{k}-art"), &x.cover, 61., 86., 7.))
        .child(content);
    role(b, t, k, &x.title, move |s, _| s.go(R::Detail(id.clone())))
}
fn empty(s: &S, t: T, l: &Layout, title: &str, msg: &str) -> El {
    col()
        .w(l.w)
        .h((l.h - 118.).clamp(195., 448.))
        .center()
        .gap(14.)
        .child(icon(&EXPLORE, 31.).color(t.muted_foreground))
        .child(sub(
            t,
            if s.loading {
                "正在获取内容…"
            } else {
                title
            },
        ))
        .child(hint(t, msg))
}
fn load_more(s: &S, t: T, l: &Layout) -> El {
    let line = row().w_full().center().gap(12.);
    match &s.tail {
        Tail::Idle => {
            let generation = s.generation;
            let spec = IntersectionSpec::new()
                .root(format!("body{}", s.view_id))
                .root_margin([0., 0., l.h, 0.]);
            line.key(format!("more{generation}")).h(1.).on_intersection(
                spec,
                move |s: &mut S, entry, tx| {
                    if entry.is_intersecting && generation == s.generation {
                        s.load_more();
                    } else {
                        tx.live_only();
                    }
                },
            )
        }
        Tail::Loading => line.child(hint(t, "正在加载更多…")),
        Tail::Failed(error) => line
            .child(label(error, 13., 500., t.danger).max_w(l.w - 92.).wrap())
            .child(chip(t, "retry-more", "重试", false, |s, _| s.load_more())),
    }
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
            s.go(R::Library(cat, String::new()))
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
            |s, _| {
                s.sort = !s.sort;
                s.update_rows();
            },
        ));
    }
    let mut top = col().w(l.w).gap(15.).child(tabs);
    if !s.page.genres.is_empty() {
        let mut buttons = vec![(
            2,
            chip(t, "all-genre", "全部", g.is_empty(), move |s, _| {
                s.go(R::Library(c, String::new()))
            }),
        )];
        for (idx, (value, name)) in s.page.genres.iter().enumerate() {
            let v = value.clone();
            buttons.push((
                name.chars().count(),
                chip(t, format!("genre{idx}"), name, value == g, move |s, _| {
                    s.go(R::Library(c, v.clone()))
                }),
            ));
        }
        top = top.child(tags(l, buttons));
    }
    top
}
fn charts(s: &S, t: T, l: &Layout, chart: Chart) -> El {
    let mut out = col().w(l.w).gap(15.);
    let buttons = Chart::ALL
        .iter()
        .copied()
        .map(|x| {
            (
                x.name().chars().count(),
                chip(t, x.slug(), x.name(), x == chart, move |s, _| {
                    s.go(R::Charts(x))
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
    out.child(
        col()
            .key("rankings")
            .w(l.w)
            .gaps(15., l.gap)
            .virtual_grid_cols(cols)
            .virtual_grid(
                s.page.items.len(),
                (width, 105.),
                |s: &S, i| s.page.items[i].id.as_str().into(),
                move |s: &S, i| {
                    let x = &s.page.items[i];
                    rank_card(s, t, x, i + 1, width, &format!("rank-{}", x.id))
                },
            ),
    )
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
        .hover(t.muted)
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
            label(&a.name, 14., 590., t.foreground)
                .max_w(w)
                .max_lines(1)
                .ellipsis("…"),
        );
    if !a.role.is_empty() {
        b = b.child(hint(t, &a.role).max_w(w).max_lines(1).ellipsis("…"))
    }
    role(b, t, key, &a.name, move |s, _| s.go(R::Actor(id.clone())))
}
fn actor_columns(l: &Layout) -> usize {
    (l.w / 113.).floor().max(3.) as usize
}
fn actors(s: &S, t: T, l: &Layout, people: &[impl Borrow<Person>]) -> El {
    let columns = actor_columns(l);
    let mut out = col().w(l.w).gap(12.);
    for (r, chunk) in people.chunks(columns).enumerate() {
        let mut lane = row().w(l.w).gap(8.);
        for (i, a) in chunk.iter().enumerate() {
            lane = lane.child(actor(
                s,
                t,
                a.borrow(),
                (l.w + 8.) / columns as f32 - 8.,
                &format!("who{r}-{i}"),
            ))
        }
        out = out.child(lane);
    }
    out
}
fn people_grid(s: &S, t: T, l: &Layout) -> El {
    let cols = actor_columns(l);
    let width = (l.w + 8.) / cols as f32 - 8.;
    col()
        .key("people")
        .w(l.w)
        .gaps(12., 8.)
        .virtual_grid_cols(cols)
        .virtual_grid(
            s.people().len(),
            (width, width.min(90.) + 62.),
            |s: &S, i| s.people()[i].id.as_str().into(),
            move |s: &S, i| {
                let person = &s.people()[i];
                actor(s, t, person, width, &format!("who-{}", person.id))
            },
        )
}
fn stars(s: &S, t: T, l: &Layout) -> El {
    if !s.page.actors.is_empty() {
        people_grid(s, t, l)
    } else if !s.loading && s.error.is_none() {
        empty(s, t, l, "暂无上榜演员", "请稍后重试")
    } else {
        el()
    }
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
    if s.list_len() == 0 {
        return list.child(empty(
            s,
            t,
            l,
            "还没有观看记录",
            "在映刻播放后，可在这里继续观看",
        ));
    }
    let (width, narrow) = (l.w, l.narrow);
    list.child(col().w(width).key("history-list").gap(13.).virtual_rows(
        s.list_len(),
        108.,
        |s: &S, i| s.list_item(i).id.as_str().into(),
        move |s: &S, i| history_row(s, t, width, narrow, i),
    ))
}
fn history_row(s: &S, t: T, width: f32, narrow: bool, n: usize) -> El {
    let x = s.list_item(n);
    let id = x.id.clone();
    let id2 = id.clone();
    let p = &s.lib.history[&id];
    let w = (width - if narrow { 161. } else { 316. }).clamp(120., 440.);
    let status = if p.completed {
        "已看完".into()
    } else {
        format!("{} / {}", timestamp(p.position), timestamp(p.duration))
    };
    let details = col()
        .gap(11.)
        .w(w)
        .child(line(&x.title, 16., 630., t.foreground, w))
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
    let mut lane = row().w(width).center_y().gap(6.).child(main).child(space());
    if !narrow {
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
    col()
        .gap(13.)
        .child(lane.child(btn(
            t,
            format!("forget{n}"),
            &CROSS,
            "删除观看记录",
            move |s, _| s.forget(Some(id2.clone())),
        )))
        .child(rule(t))
}
fn gallery(s: &S, t: T, l: &Layout) -> El {
    let mut list = col().w(l.w).gap(21.);
    match &s.route {
        R::Library(c, g) => list = list.child(categories(s, t, l, *c, g)),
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
                    let people = &s.page.actors;
                    let count = people.len().min(if l.narrow { 3 } else { 7 });
                    list = list
                        .child(sub(t, "合作演员"))
                        .child(actors(s, t, l, &people[..count]));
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
        R::Search(q) if !q.is_empty() => {
            if !s.people().is_empty() {
                list = list.child(people_grid(s, t, l))
            }
            if s.error.is_some() {
                list = list.child(hint(t, "以下仅匹配已浏览剧目"))
            }
        }
        _ => {}
    }
    if s.list_len() == 0 {
        let (title, msg) = match s.route {
            R::Saved => ("还没有追剧", "在发现页或剧集详情点击追剧"),
            R::Search(..) if s.error.is_some() => {
                ("已浏览剧目中没有匹配内容", "网络恢复后可以重试在线搜索")
            }
            R::Search(..) => ("没有找到匹配的内容", "尝试其他剧名、题材或演员"),
            _ => ("暂时没有内容", "请稍后重试"),
        };
        list = list.child(empty(s, t, l, title, msg));
    } else {
        let width = l.unit();
        list = list.child(
            col()
                .key("posters")
                .w(l.w)
                .gaps(25., l.gap)
                .virtual_grid_cols(l.cols)
                .virtual_grid(
                    s.list_len(),
                    (width, width / 0.706 + 52.),
                    |s: &S, i| s.list_item(i).id.as_str().into(),
                    move |s: &S, i| {
                        let x = s.list_item(i);
                        poster(s, t, x, width, &format!("grid-{}", x.id))
                    },
                ),
        )
    }
    list
}
pub fn body(s: &S, t: T, l: &Layout) -> El {
    let mut b = col().w(l.w).gap(19.);
    let title = match &s.route {
        R::Library(..) => "分类",
        R::Charts(..) => "短剧排行榜",
        R::Stars => "剧星榜",
        R::Saved => "我的追剧",
        R::History => "观看历史",
        R::Settings => "设置",
        R::Themes => return themes::view(s, t, l),
        R::Keys => "快捷键",
        R::Search(..) => "搜索结果",
        _ => "",
    };
    if !title.is_empty() {
        let mut header = row().w(l.w).center_y().gap(12.).child(heading(t, title));
        if let R::Search(q) = &s.route {
            header = header.child(line(
                format!("“{q}”"),
                15.,
                520.,
                t.muted_foreground,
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
    if s.loading && matches!(s.route, R::Detail(_)) {
        return b.child(hint(t, "正在加载剧集和分集…"));
    }
    if let Some(e) = &s.error {
        b = b.child(
            row()
                .w(l.w)
                .px(13.)
                .py(9.)
                .gap(12.)
                .radius(9.)
                .fill(t.muted)
                .center_y()
                .child(label(e, 13., 500., t.danger).w(l.w - 116.).wrap())
                .child(space())
                .child(chip(t, "retry", "重试", false, |s, _| s.reload(true))),
        )
    } else if s.loading && !matches!(s.route, R::Home) {
        b = b.child(hint(t, "正在获取红果资料…"))
    }
    if !s.page.note.is_empty() {
        b = b.child(hint(t, &s.page.note).w(l.w).wrap())
    }
    b = b.child(match &s.route {
        R::Home => home::view(s, t, l),
        R::Charts(c) => charts(s, t, l, *c),
        R::Stars => stars(s, t, l),
        R::History => history(s, t, l),
        R::Detail(id) => detail::view(s, t, l, id),
        R::Settings | R::Keys => preferences::page(s, t, l),
        _ => gallery(s, t, l),
    });
    if s.route.is_list() && s.page.more && !s.loading && s.error.is_none() {
        b = b.child(load_more(s, t, l));
    }
    b
}
