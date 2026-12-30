use super::{Layout, S, T, chip, heading, label, role};
use crate::{
    icons::{CHECK, MOON, SUN},
    theme::{self, PALETTES},
};
use rune::{El, col, el, icon, row};
use yingke_core::ThemeMode;

pub(super) fn view(s: &S, t: T, l: &Layout) -> El {
    let stacked = l.w < 400.;
    let mode_width = if stacked { (l.w - 12.) / 3. } else { 80. };
    let mut modes = row()
        .padding(3.)
        .gap(3.)
        .radius(10.)
        .fill(t.surface)
        .border(1., t.border);
    for (mode, title) in [
        (ThemeMode::System, "跟随系统"),
        (ThemeMode::Light, "浅色"),
        (ThemeMode::Dark, "深色"),
    ] {
        modes = modes.child(
            chip(
                t,
                title,
                title,
                s.settings().theme_mode == mode,
                move |s, _| s.set_theme_mode(mode),
            )
            .w(mode_width),
        );
    }
    let mut header = if stacked {
        col().gap(14.)
    } else {
        row().center_y().justify_between()
    };
    header = header.w(l.w).child(heading(t, "外观主题")).child(modes);

    let editing_dark = s.editing_dark_theme.unwrap_or(l.dark);
    let mut slots = row().w(l.w).gap(l.gap);
    let width = (l.w - l.gap) / 2.;
    for (dark, title, glyph) in [(false, "浅色配色", &SUN), (true, "深色配色", &MOON)] {
        let selected = dark == editing_dark;
        let palette = theme::palette(s.settings(), dark);
        let mut caption = row()
            .center_y()
            .gap(6.)
            .child(icon(glyph, 16.).color(t.foreground))
            .child(label(title, 14., 600., t.foreground));
        if dark == l.dark {
            caption = caption.child(label("使用中", 12., 480., t.muted_foreground));
        }
        let card = col()
            .w(width)
            .padding(12.)
            .gap(6.)
            .radius(10.)
            .fill(if selected { t.selected } else { t.surface })
            .border(
                if selected { 2. } else { 1. },
                if selected { t.primary } else { t.border },
            )
            .hover_border(t.ring)
            .child(caption)
            .child(
                label(palette.name, 13., 500., t.foreground)
                    .w(width - 24.)
                    .wrap(),
            );
        slots = slots.child(role(
            card,
            t,
            title,
            &format!("{title}，{}", palette.name),
            move |s, _| {
                s.editing_dark_theme = Some(dark);
            },
        ));
    }

    let mut out = col().w(l.w).gap(14.).child(header).child(slots);
    let selected = theme::palette(s.settings(), editing_dark);
    let columns = ((l.w + l.gap) / (174. + l.gap)).floor().clamp(2., 5.) as usize;
    let w = (l.w + l.gap) / columns as f32 - l.gap;
    for chunk in PALETTES.chunks(columns) {
        let mut lane = row().w(l.w).gap(l.gap);
        for a in chunk {
            let active = a.id == selected.id;
            let width = w - 18.;
            let mut card = col()
                .w(w)
                .padding(9.)
                .radius(12.)
                .gap(9.)
                .border(
                    if active { 2. } else { 1. },
                    if active { t.primary } else { t.border },
                )
                .hover_border(t.ring)
                .child(preview(a, width))
                .child(label(a.name, 13., 580., t.foreground).w(width).wrap());
            if active {
                card = card.child(
                    el().absolute(w - 36., 15.)
                        .size(21., 21.)
                        .center()
                        .radius(11.)
                        .fill(t.primary)
                        .child(icon(&CHECK, 15.).color(t.primary_foreground)),
                );
            }
            lane = lane.child(role(card, t, a.name, a.name, move |s, _| {
                if editing_dark {
                    s.lib.settings.dark_theme = a.id;
                } else {
                    s.lib.settings.light_theme = a.id;
                }
                s.persist()
            }));
        }
        out = out.child(lane);
    }
    out
}

fn preview(a: T, width: f32) -> El {
    let mut side = col()
        .size(width * 0.25, 90.)
        .padding(6.)
        .gap(7.)
        .fill(a.sidebar)
        .child(el().size(12., 12.).radius(4.).fill(a.primary));
    for i in 0..4 {
        side = side.child(
            el().w_full()
                .h(if i == 0 { 11. } else { 5. })
                .radius(3.)
                .fill(if i == 0 { a.selected } else { a.border }),
        )
    }
    let mut pics = row().gap(5.);
    for _ in 0..3 {
        pics = pics.child(
            el().size((width * 0.75 - 30.) / 3., 26.)
                .radius(4.)
                .fill(a.muted),
        )
    }
    row()
        .size(width, 90.)
        .border(1., a.border)
        .radius(7.)
        .clip_rounded(7.)
        .fill(a.background)
        .child(side)
        .child(
            col()
                .size(width * 0.75, 90.)
                .padding(10.)
                .gap(7.)
                .child(el().w(width * 0.32).h(6.).radius(3.).fill(a.foreground))
                .child(el().w(width * 0.56).h(4.).radius(2.).fill(a.border))
                .child(el().size(38., 13.).radius(4.).fill(a.primary))
                .child(pics),
        )
}
