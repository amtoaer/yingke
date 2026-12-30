use super::{R, S, T, btn, chip, label, role};
use crate::icons::{LEFT, PLAY, RIGHT};
use crate::state::EPISODES_PER_BLOCK;
use rune::{El, col, icon, row};
use std::ops::Range;
use yingke_core::Show;

pub(super) fn range(count: usize, block: usize) -> Range<usize> {
    let first = block.min(count.saturating_sub(1) / EPISODES_PER_BLOCK) * EPISODES_PER_BLOCK;
    first..(first + EPISODES_PER_BLOCK).min(count)
}

pub(super) fn grid(s: &S, t: T, x: &Show, w: f32, cols: usize) -> El {
    let count = x.episodes.len();
    let mut list = col().w(w).gap(9.);
    let blocks = count.div_ceil(EPISODES_PER_BLOCK);
    let visible = range(count, s.block);
    let block = visible.start / EPISODES_PER_BLOCK;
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
            let indices = range(count, i);
            let first = indices.start;
            let last = indices.end - 1;
            tabs = tabs.child(
                chip(
                    t,
                    format!("range{i}"),
                    &format!(
                        "{}–{}",
                        x.episodes[first].number(first),
                        x.episodes[last].number(last)
                    ),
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
    let watching = s.route == R::Player;
    let current = if watching {
        Some(s.player.index)
    } else {
        s.lib.history.get(&x.id).and_then(|p| p.locate(x))
    };
    let end = visible.end;
    for start in visible.step_by(cols) {
        let mut lane = row().gap(8.);
        for idx in start..(start + cols).min(end) {
            let id = x.id.clone();
            let now = current == Some(idx);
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
                move |s, _| s.select_episode(&id, idx),
            ));
        }
        list = list.child(lane);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::range;

    #[test]
    fn blocks_cover_whole_and_partial_groups_and_clamp_after_a_refresh() {
        assert_eq!(range(0, 0), 0..0);
        assert_eq!(range(24, 0), 0..24);
        assert_eq!(range(25, 1), 24..25);
        assert_eq!(range(79, 3), 72..79);
        assert_eq!(range(48, 3), 24..48);
    }
}
