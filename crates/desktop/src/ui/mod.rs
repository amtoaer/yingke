mod catalogue;
mod episodes;
mod navigation;
mod preferences;
mod themes;
mod watch;
use crate::{
    icons::LOGO,
    state::{Route as R, State as S},
    theme::{self, MEDIA, Palette},
};
use navigation::{recent_searches, side, topbar};
use rune::{
    Color, Cursor, Cx, El, Icon, ScrollSpec, SurfaceFit, Tx, col, el, icon, row, text,
    tok::TextStyle,
};
pub use watch::toggle_pip;

type T = &'static Palette;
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
    el().h(1.).w_full().fill(t.border)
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
        .focus_ring(2., 2., t.ring)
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
            .hover(t.accent)
            .help(help)
            .child(icon(g, 18.).color(t.foreground)),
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
        t.primary_foreground
    } else {
        t.foreground
    };
    let mut b = row().h(37.).gap(7.).center().px(14.).radius(8.);
    b = if primary {
        b.fill(t.primary).hover(t.primary.alpha(0.87))
    } else {
        b.border(1., t.border).fill(t.surface).hover(t.muted)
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
        b.fill(t.primary)
    } else {
        b.hover(t.muted)
    };
    role(
        b.child(label(
            name,
            13.,
            if on { 620. } else { 470. },
            if on {
                t.primary_foreground
            } else {
                t.muted_foreground
            },
        )),
        t,
        id,
        name,
        act,
    )
}
fn heading(t: T, s: &str) -> El {
    label(s, 24., 670., t.foreground)
}
fn sub(t: T, s: &str) -> El {
    label(s, 19., 650., t.foreground)
}
fn hint(t: T, s: impl AsRef<str>) -> El {
    label(s, 13., 440., t.muted_foreground)
}
fn image(s: &S, t: T, k: &str, url: &str, w: f32, h: f32, r: f32) -> El {
    let mut part = el().size(w, h).radius(r).fill(t.muted);
    if let Some(img) = s.net.as_ref().and_then(|n| n.images.peek(url)) {
        part = part.pixels_fit(img.pixels(), SurfaceFit::Fill)
    } else {
        part = part
            .center()
            .child(icon(&LOGO, (w * 0.35).min(40.)).color(t.muted_foreground.alpha(0.5)));
    }
    if url.is_empty() {
        return part;
    }
    let url = url.to_owned();
    // A refresh cancels old image work even when grid indices stay the same.
    part.key(format!("{k}-{}", s.view_id))
        .on_visible(move |s: &mut S, yes, _| {
            if let Some(net) = &mut s.net {
                net.image(&url, yes)
            }
        })
}
struct Layout {
    w: f32,
    h: f32,
    cols: usize,
    gap: f32,
    narrow: bool,
    dark: bool,
}
impl Layout {
    fn unit(&self) -> f32 {
        (self.w + self.gap) / self.cols as f32 - self.gap
    }
}
pub fn view(s: &S, cx: &mut Cx<S>) -> El {
    let (w, h) = cx.window_size();
    s.full.set(cx.is_full_screen());
    let dark = s.settings().theme_mode.is_dark(cx.system_dark());
    let t = theme::palette(s.settings(), dark);
    let mut root = el().size(w, h).fill(t.background);
    if s.route == R::Player {
        root = root.child(watch::view(s, t, w, h, cx.double_click_interval()))
    } else {
        let narrow = w <= 760.;
        let base = if w <= 1040. {
            180.
        } else if w <= 1220. {
            192.
        } else {
            218.
        };
        let sw = if narrow {
            0.
        } else if s.compact || w <= 900. {
            68.
        } else {
            s.sidebar_drag.unwrap_or_else(|| {
                navigation::clamp_sidebar_width(base + s.settings().sidebar_width_offset)
            })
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
            dark,
        };
        let body = catalogue::body(s, t, &l);
        let scroll = col()
            .key(format!("body{}", s.view_id))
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
        let scroll = if s.route.is_list() {
            let view = s.view_id;
            scroll.on_scroll_offset_state(move |s: &mut S, pos, tx| {
                tx.live_only();
                if s.view_id != view {
                    return;
                }
                if let Some(y) = s.restore_y.take() {
                    tx.scroll_to_instant(format!("body{view}"), 0., y);
                } else {
                    s.scroll_y = pos.offset[1];
                }
            })
        } else {
            scroll
        };
        layout = layout.child(
            col()
                .size(avail, h)
                .child(topbar(s, t, &l, avail, top, pad, query))
                .child(scroll),
        );
        root = root.child(layout);
        if sw >= 180. {
            root = root.child(navigation::divider(t, sw, h, base));
        }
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
                        .fill(MEDIA.scrim.alpha(0.44))
                        .on_press(|s: &mut S| s.drawer = false),
                )
                .child(side(s, t, 215., h, top).absolute(0., 0.))
        }
        if let Some((msg, _)) = &s.alert {
            root = root.child(toast(t, msg, w, h - 86.));
        }
    }
    root
}

fn toast(t: T, msg: &str, w: f32, y: f32) -> El {
    row().absolute(0., y.max(10.)).w(w).center().child(
        row().px(18.).py(11.).radius(10.).fill(t.foreground).child(
            label(msg, 14., 550., t.background)
                .max_w((w - 50.).max(1.))
                .max_lines(1)
                .ellipsis("…"),
        ),
    )
}
