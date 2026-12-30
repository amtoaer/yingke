use super::{actor_columns, actors, empty, fav, grid, launch, meta, tags};
use crate::ui::{
    Layout, R, S, T, chip, clip, episodes, hint, image, label, line, rule, space, sub,
};
use rune::{El, col, row, tok::TextStyle};
use yingke_core::Show;

pub(super) fn view(s: &S, t: T, l: &Layout, id: &str) -> El {
    let Some(x) = s.lib.shows.get(id) else {
        return empty(s, t, l, "未找到剧集资料", "请稍后重试");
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
                if x.total > 0 && (!x.tags.is_empty() || !x.metric.is_empty()) {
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
    let add_intro = |parent: El| {
        if x.intro.is_empty() {
            return parent;
        }
        let info = label(&x.intro, 14., 450., t["foreground"])
            .font(TextStyle::new(14., 450.).lh(25.))
            .w(if small { l.w } else { w })
            .wrap()
            .max_lines(if s.expanded { 120 } else { 4 })
            .ellipsis("…");
        let parent = parent.child(info);
        if small || x.intro.chars().count() > (w / 14.) as usize * 4 {
            parent.child(chip(
                t,
                "expand",
                if s.expanded { "收起" } else { "展开剧情" },
                false,
                |s, _| s.expanded = !s.expanded,
            ))
        } else {
            parent
        }
    };
    let actions = || {
        row()
            .gap(10.)
            .child(launch(s, t, x, "play"))
            .child(fav(s, t, x, "save"))
    };
    if !small {
        panel = add_intro(panel).child(actions());
    }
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
            .child(panel),
    );
    if small {
        page = add_intro(page.child(actions()));
    }
    if let Some(group) = &x.group {
        let mut seasons = s
            .lib
            .shows
            .values()
            .filter(|other| other.group.as_ref() == Some(group))
            .collect::<Vec<_>>();
        if seasons.len() > 1 {
            seasons.sort_by_cached_key(|s| (yingke_core::numeric(&s.title), s.title.as_str()));
            let buttons = seasons
                .iter()
                .enumerate()
                .map(|(n, y)| {
                    let key = y.id.clone();
                    let title = clip(&y.title, 14);
                    let mut button =
                        chip(t, format!("season{n}"), &title, y.id == id, move |s, _| {
                            s.go(R::Detail(key.clone()))
                        });
                    if title != y.title {
                        button = button.help(&y.title).label(&y.title);
                    }
                    (title.chars().count(), button)
                })
                .collect();
            page = page.child(sub(t, "同系列")).child(tags(l, buttons))
        }
    }
    if !x.people.is_empty() {
        let show_all = s.show_all;
        let columns = actor_columns(l);
        let more = x.people.len() > columns;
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
        let limit = if show_all { 60 } else { columns };
        let cast = &x.people[..x.people.len().min(limit)];
        page = page.child(col().gap(9.).child(heading).child(actors(s, t, l, cast)));
    }
    page = page.child(rule(t));
    let complete = x.episodes_complete();
    let count = if complete {
        format!("全 {} 集", x.total)
    } else if x.total > 0 {
        format!("已加载 {} / {} 集", x.episodes.len(), x.total)
    } else {
        "暂未加载分集".into()
    };
    let mut heading = row()
        .w(l.w)
        .center_y()
        .gap(9.)
        .child(sub(t, "选集"))
        .child(hint(t, count))
        .child(space());
    if !complete && !s.loading && s.error.is_none() {
        heading = heading.child(chip(t, "reload-episodes", "重新加载", false, |s, _| {
            s.reload(true)
        }));
    }
    let mut section = col().w(l.w).gap(12.).child(heading);
    if !x.episodes.is_empty() {
        section = section.child(episodes::grid(s, t, x, l.w, if l.narrow { 6 } else { 12 }));
    }
    page = page.child(section);
    let related = related_shows(s, x, l.cols);
    if !related.is_empty() {
        page = page
            .child(sub(t, "相关推荐"))
            .child(grid(s, t, l, &related, "related"))
    }
    page
}

fn related_shows<'a>(s: &'a S, x: &Show, limit: usize) -> Vec<&'a Show> {
    if !s.page.related.is_empty() {
        return s
            .page
            .related
            .iter()
            .filter(|item| {
                !s.lib.shows.get(&item.id).is_some_and(|candidate| {
                    candidate.group.is_some() && candidate.group == x.group
                })
            })
            .take(limit)
            .collect();
    }
    let mut related = s
        .lib
        .shows
        .values()
        .filter(|item| item.id != x.id)
        .filter(|other| {
            other
                .people
                .iter()
                .any(|p| x.people.iter().any(|q| p.id == q.id))
                || other.tags.iter().any(|tag| x.tags.contains(tag))
        })
        .collect::<Vec<_>>();
    related.sort_by_key(|v| v.title.as_str());
    related.truncate(limit);
    related
}
